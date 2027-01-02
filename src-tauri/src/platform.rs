//! What differs between Linux, macOS and Windows: finding programs, the shell, opening folders.

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// PATH with ~/.local/bin first: apps started from a desktop menu often lack it, and a
/// pipx install there must win over an older system copy.
pub fn search_path() -> Vec<PathBuf> {
    let mut dirs: Vec<PathBuf> = std::env::var_os("PATH").map(|p| std::env::split_paths(&p).collect()).unwrap_or_default();
    if dirs.is_empty() && cfg!(unix) {
        dirs = ["/usr/local/bin", "/usr/bin", "/bin"].iter().map(PathBuf::from).collect();
    }
    if let Some(lb) = dirs::home_dir().map(|h| h.join(".local").join("bin")) {
        dirs.retain(|d| d != &lb);
        dirs.insert(0, lb);
    }
    dirs
}

/// The PATH value given to tools and terminals.
pub fn path_env() -> OsString {
    std::env::join_paths(search_path()).unwrap_or_else(|_| std::env::var_os("PATH").unwrap_or_default())
}

/// Extensions Windows runs without being typed: ".exe", ".cmd"…
fn exe_suffixes() -> Vec<String> {
    if cfg!(windows) {
        let v = std::env::var("PATHEXT").unwrap_or_else(|_| ".COM;.EXE;.BAT;.CMD".into());
        let mut out: Vec<String> = vec![String::new()];
        out.extend(v.split(';').filter(|s| !s.is_empty()).map(|s| s.to_lowercase()));
        out
    } else {
        vec![String::new()]
    }
}

/// Full path of a program, by name (searched in PATH) or by path.
pub fn which(program: &str) -> Option<PathBuf> {
    let suffixes = exe_suffixes();
    let with_suffix = |base: &Path| suffixes.iter().map(|s| PathBuf::from(format!("{}{s}", base.display()))).find(|p| p.is_file());
    if program.contains('/') || program.contains(std::path::MAIN_SEPARATOR) {
        return with_suffix(Path::new(program));
    }
    search_path().into_iter().find_map(|d| with_suffix(&d.join(program)))
}

/// The user's shell for the terminal tab.
pub fn shell() -> String {
    if cfg!(windows) {
        if let Some(p) = which("pwsh").or_else(|| which("powershell")) {
            return p.to_string_lossy().into_owned();
        }
        return std::env::var("COMSPEC").unwrap_or_else(|_| "cmd.exe".into());
    }
    std::env::var("SHELL").ok().filter(|s| !s.is_empty()).unwrap_or_else(|| {
        if cfg!(target_os = "macos") { "/bin/zsh".into() } else { "/bin/bash".into() }
    })
}

/// A console program run in the background (a tool, curl, reg). The app is a window program
/// on Windows, so each console program would open a console window of its own: not there.
pub fn quiet(program: impl AsRef<std::ffi::OsStr>) -> Command {
    #[allow(unused_mut)]
    let mut c = Command::new(program);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        c.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    c
}

/// Start a program that outlives the call (a browser, a file manager) and reap it when it
/// exits, so no zombie process is left behind.
pub fn spawn_detached(mut c: Command, what: &str) -> Result<(), String> {
    let mut child = c.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn().map_err(|e| format!("Could not open {what}: {e}"))?;
    std::thread::spawn(move || {
        let _ = child.wait();
    });
    Ok(())
}

/// Show a folder in the file manager.
pub fn open_folder(p: &Path) -> Result<(), String> {
    let opener = if cfg!(windows) {
        "explorer"
    } else if cfg!(target_os = "macos") {
        "open"
    } else {
        "xdg-open"
    };
    let mut c = Command::new(opener);
    c.arg(p);
    spawn_detached(c, &p.display().to_string())
}

/// Open a web page in the default browser.
pub fn open_url(url: &str) -> Result<(), String> {
    let c = if cfg!(windows) {
        let mut c = Command::new("rundll32");
        c.args(["url.dll,FileProtocolHandler", url]);
        c
    } else {
        let mut c = Command::new(if cfg!(target_os = "macos") { "open" } else { "xdg-open" });
        c.arg(url);
        c
    };
    spawn_detached(c, "the browser")
}

pub fn os_name() -> &'static str {
    if cfg!(windows) {
        "Windows"
    } else if cfg!(target_os = "macos") {
        "macOS"
    } else {
        "Linux"
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_programs() {
        let name = if cfg!(windows) { "cmd" } else { "sh" };
        assert!(which(name).is_some(), "{name} not found");
        assert!(which("surely-not-a-program-xyz").is_none());
        assert!(!shell().is_empty());
        let first = search_path().into_iter().next().unwrap();
        assert!(first.ends_with(Path::new(".local").join("bin")));
    }
}
