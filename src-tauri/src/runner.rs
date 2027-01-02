//! Processes started from the app: interactive terminals (a real PTY) and tool runs.
//!
//! Terminal bytes go to the window as `pty-data` events (base64, so a UTF-8
//! character split across two reads is not broken). A tool run streams its
//! output as `run-output`, and `run-done` carries the parsed batch for review.

use crate::adapters;
use crate::import::Batch;
use base64::Engine;
use portable_pty::{native_pty_system, Child as PtyChild, CommandBuilder, MasterPty, PtySize};
use serde::Serialize;
use std::collections::HashMap;
use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Stdio};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tauri::{AppHandle, Emitter};

static NEXT_ID: AtomicU32 = AtomicU32::new(1);

struct Pty {
    writer: Box<dyn Write + Send>,
    master: Box<dyn MasterPty + Send>,
    child: Box<dyn PtyChild + Send + Sync>,
}

#[derive(Default)]
pub struct Procs {
    ptys: Mutex<HashMap<u32, Pty>>,
    runs: Mutex<HashMap<u32, Arc<Mutex<Child>>>>,
}

#[derive(Serialize, Clone)]
struct PtyData {
    id: u32,
    data: String,
}

#[derive(Serialize, Clone)]
struct RunOutput {
    id: u32,
    line: String,
    err: bool,
}

#[derive(Serialize, Clone)]
pub struct RunDone {
    pub id: u32,
    pub tool: String,
    pub value: String,
    pub code: Option<i32>,
    pub cancelled: bool,
    pub dir: String,
    pub batch: Option<Batch>,
    pub error: Option<String>,
}

#[derive(Serialize, Clone)]
pub struct RunStarted {
    pub id: u32,
    pub tool: String,
    pub value: String,
    pub command: String,
    pub dir: String,
}

fn path_env() -> std::ffi::OsString {
    crate::platform::path_env()
}

fn shell_quote(s: &str) -> String {
    if !s.is_empty() && s.chars().all(|c| c.is_ascii_alphanumeric() || "-_./:@=+,".contains(c)) {
        s.to_string()
    } else {
        format!("'{}'", s.replace('\'', "'\\''"))
    }
}

// ---------------- terminal ----------------

impl Procs {
    pub fn pty_open(&self, app: AppHandle, cwd: &Path, cols: u16, rows: u16) -> Result<u32, String> {
        let pair = native_pty_system()
            .openpty(PtySize { rows, cols, pixel_width: 0, pixel_height: 0 })
            .map_err(|e| e.to_string())?;
        let shell = crate::platform::shell();
        let mut cmd = CommandBuilder::new(&shell);
        cmd.cwd(cwd);
        cmd.env("TERM", "xterm-256color");
        cmd.env("COLORTERM", "truecolor");
        cmd.env("PATH", path_env());
        cmd.env("MNEMOSYNE_CASE_DIR", cwd);
        let child = pair.slave.spawn_command(cmd).map_err(|e| e.to_string())?;
        drop(pair.slave);
        let mut reader = pair.master.try_clone_reader().map_err(|e| e.to_string())?;
        let writer = pair.master.take_writer().map_err(|e| e.to_string())?;
        let id = NEXT_ID.fetch_add(1, Ordering::SeqCst);
        std::thread::spawn(move || {
            let b64 = base64::engine::general_purpose::STANDARD;
            let mut buf = [0u8; 8192];
            loop {
                match reader.read(&mut buf) {
                    Ok(0) | Err(_) => break,
                    Ok(n) => {
                        let _ = app.emit("pty-data", PtyData { id, data: b64.encode(&buf[..n]) });
                    }
                }
            }
            let _ = app.emit("pty-exit", id);
        });
        self.ptys.lock().map_err(|e| e.to_string())?.insert(id, Pty { writer, master: pair.master, child });
        Ok(id)
    }

    pub fn pty_write(&self, id: u32, data: &str) -> Result<(), String> {
        let mut m = self.ptys.lock().map_err(|e| e.to_string())?;
        let p = m.get_mut(&id).ok_or("Terminal is closed")?;
        p.writer.write_all(data.as_bytes()).map_err(|e| e.to_string())?;
        p.writer.flush().map_err(|e| e.to_string())
    }

    pub fn pty_resize(&self, id: u32, cols: u16, rows: u16) -> Result<(), String> {
        let m = self.ptys.lock().map_err(|e| e.to_string())?;
        if let Some(p) = m.get(&id) {
            p.master
                .resize(PtySize { rows, cols, pixel_width: 0, pixel_height: 0 })
                .map_err(|e| e.to_string())?;
        }
        Ok(())
    }

    pub fn pty_close(&self, id: u32) -> Result<(), String> {
        if let Some(mut p) = self.ptys.lock().map_err(|e| e.to_string())?.remove(&id) {
            let _ = p.child.kill();
        }
        Ok(())
    }

    // ---------------- tool runs ----------------

    /// Start `tool` for one node. Output files land in `<case>/runs/<time>-<tool>/`.
    /// `annotate` marks candidates already on the graph before the batch is sent.
    pub fn run_tool(
        self: &Arc<Self>,
        app: AppHandle,
        case_dir: &Path,
        tool: &str,
        kind: &str,
        value: &str,
        annotate: impl Fn(&mut Batch) + Send + 'static,
    ) -> Result<RunStarted, String> {
        let plan = adapters::plan(tool, kind, value)?;
        let name = plan.name.clone();
        let folder: String = name.chars().map(|c| if c.is_ascii_alphanumeric() || c == '-' { c } else { '_' }).take(30).collect();
        let safe: String = value.chars().map(|c| if c.is_ascii_alphanumeric() || c == '.' || c == '-' { c } else { '_' }).take(40).collect();
        let dir: PathBuf = case_dir
            .join("runs")
            .join(format!("{}-{folder}-{safe}", chrono::Utc::now().format("%Y%m%d-%H%M%S")));
        std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        let command = plan.shown.clone().unwrap_or_else(|| {
            std::iter::once(Path::new(&plan.program).file_name().map(|f| f.to_string_lossy().to_string()).unwrap_or_default())
                .chain(plan.args.iter().map(|a| shell_quote(a)))
                .collect::<Vec<_>>()
                .join(" ")
        });
        std::fs::write(dir.join("command.txt"), format!("{command}\n")).map_err(|e| e.to_string())?;
        // What ran on what: Leads reads it to know which checks were done.
        let rec = serde_json::json!({ "tool": tool, "kind": kind, "value": value, "started_utc": chrono::Utc::now().format("%Y-%m-%dT%H:%M:%SZ").to_string() });
        std::fs::write(dir.join("run.json"), rec.to_string()).map_err(|e| e.to_string())?;

        let mut child = crate::platform::quiet(&plan.program)
            .args(&plan.args)
            .current_dir(&dir)
            .env("PATH", path_env())
            .env("PYTHONUNBUFFERED", "1")
            .env("NO_COLOR", "1")
            .envs(plan.env.iter().map(|(k, v)| (k.as_str(), v.as_str())))
            .stdin(if plan.stdin.is_some() { Stdio::piped() } else { Stdio::null() })
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|e| format!("Could not start {tool}: {e}"))?;
        if let (Some(text), Some(mut input)) = (plan.stdin.as_ref(), child.stdin.take()) {
            // Small (a curl config): written at once, then closed so the program goes on.
            input.write_all(text.as_bytes()).map_err(|e| format!("Could not start {tool}: {e}"))?;
        }
        let id = NEXT_ID.fetch_add(1, Ordering::SeqCst);
        let out = child.stdout.take().ok_or("no stdout")?;
        let err = child.stderr.take().ok_or("no stderr")?;
        let child = Arc::new(Mutex::new(child));
        self.runs.lock().map_err(|e| e.to_string())?.insert(id, child.clone());

        let collected = Arc::new(Mutex::new(String::new()));
        let pump = |stream: Box<dyn Read + Send>, is_err: bool, keep: Option<Arc<Mutex<String>>>, file: PathBuf, app: AppHandle| {
            std::thread::spawn(move || {
                let mut log = std::fs::File::create(file).ok();
                for line in BufReader::new(stream).lines().map_while(Result::ok) {
                    let clean = strip_ansi(&line);
                    if let Some(f) = log.as_mut() {
                        let _ = writeln!(f, "{clean}");
                    }
                    if let Some(k) = &keep {
                        if let Ok(mut s) = k.lock() {
                            s.push_str(&clean);
                            s.push('\n');
                        }
                    }
                    let _ = app.emit("run-output", RunOutput { id, line: clean, err: is_err });
                }
            })
        };
        let t1 = pump(Box::new(out), false, Some(collected.clone()), dir.join("stdout.txt"), app.clone());
        let t2 = pump(Box::new(err), true, None, dir.join("stderr.txt"), app.clone());

        let started = RunStarted { id, tool: name.clone(), value: value.into(), command: command.clone(), dir: dir.to_string_lossy().to_string() };
        let me = self.clone();
        let (tool_id, kind, value) = (tool.to_string(), kind.to_string(), value.to_string());
        std::thread::spawn(move || {
            let status = loop {
                match child.lock().map(|mut c| c.try_wait()) {
                    Ok(Ok(Some(s))) => break Some(s),
                    Ok(Ok(None)) => std::thread::sleep(Duration::from_millis(150)),
                    _ => break None,
                }
            };
            let _ = (t1.join(), t2.join());
            let cancelled = me.runs.lock().map(|mut m| m.remove(&id).is_none()).unwrap_or(false);
            let stdout = collected.lock().map(|s| s.clone()).unwrap_or_default();
            let (batch, error) = if cancelled {
                (None, Some("Cancelled".to_string()))
            } else {
                match adapters::parse(&tool_id, &kind, &value, &dir, &stdout, &command) {
                    Ok(mut b) => {
                        annotate(&mut b);
                        (Some(b), None)
                    }
                    Err(e) => (None, Some(e)),
                }
            };
            let _ = app.emit(
                "run-done",
                RunDone {
                    id,
                    tool: name,
                    value,
                    code: status.and_then(|s| s.code()),
                    cancelled,
                    dir: dir.to_string_lossy().to_string(),
                    batch,
                    error,
                },
            );
        });
        Ok(started)
    }

    pub fn run_cancel(&self, id: u32) -> Result<(), String> {
        if let Some(c) = self.runs.lock().map_err(|e| e.to_string())?.remove(&id) {
            let _ = c.lock().map(|mut c| c.kill());
        }
        Ok(())
    }

    pub fn shutdown(&self) {
        if let Ok(mut m) = self.ptys.lock() {
            for (_, mut p) in m.drain() {
                let _ = p.child.kill();
            }
        }
        if let Ok(mut m) = self.runs.lock() {
            for (_, c) in m.drain() {
                let _ = c.lock().map(|mut c| c.kill());
            }
        }
    }
}

/// Remove colour and cursor escape codes from a line of tool output.
pub fn strip_ansi(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut it = s.chars().peekable();
    while let Some(c) = it.next() {
        if c == '\x1b' {
            if it.peek() == Some(&'[') {
                it.next();
                while let Some(&n) = it.peek() {
                    it.next();
                    if n.is_ascii_alphabetic() {
                        break;
                    }
                }
            } else {
                it.next();
            }
        } else if c == '\r' {
            out.clear(); // progress bars redraw the line
        } else {
            out.push(c);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strips_colour_and_progress() {
        assert_eq!(strip_ansi("\x1b[1;32m[+]\x1b[0m GitHub: https://x"), "[+] GitHub: https://x");
        assert_eq!(strip_ansi("10%\r50%\rdone"), "done");
        assert_eq!(shell_quote("a b'c"), "'a b'\\''c'");
        assert_eq!(shell_quote("example.org"), "example.org");
    }
}
