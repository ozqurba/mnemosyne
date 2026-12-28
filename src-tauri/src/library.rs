//! Ready-made tool files that come with the app. "Add" copies one into the tools folder,
//! approved, since the user saw its command in the library.

use crate::custom::{self, home, parse_file};
use crate::platform::which;
use serde::Serialize;
use std::fs;

macro_rules! files {
    ($($f:literal),* $(,)?) => { &[$(($f, include_str!(concat!("../../examples/tools/", $f)))),*] };
}

/// Tool files, then the scripts some of them run (copied along, same name before the dot).
const TOOLS: &[(&str, &str)] = files!(
    "theharvester.toml", "subfinder.toml", "amass.toml", "crtsh.toml", "dnstwist.toml", "urlscan.toml",
    "httpx.toml", "shodan-internetdb.toml", "ip-location.toml", "nmap.toml", "traceroute.toml",
    "phoneinfoga.toml", "shodan.toml", "virustotal-domain.toml", "virustotal-ip.toml", "hunter.toml", "hibp.toml",
    "securitytrails.toml", "abuseipdb.toml", "greynoise.toml", "my-lookup.toml",
);
const SCRIPTS: &[(&str, &str)] = files!("my-lookup.py");

#[derive(Serialize)]
pub struct LibTool {
    pub file: String,
    pub name: String,
    pub takes: Vec<String>,
    pub about: String,
    pub command: String,
    pub install: String,
    pub homepage: String,
    pub sends: String,
    /// API keys it needs, and whether each is saved.
    pub keys: Vec<(String, bool)>,
    /// The program it runs is found on this computer.
    pub installed: bool,
    /// A different program of the same name is installed instead.
    pub other_program: String,
    /// "" not added, "same" added as in the library, "edited" a file of that name differs.
    pub added: String,
}

pub fn list() -> Vec<LibTool> {
    let dir = custom::dir();
    let saved = crate::keys::saved_names();
    TOOLS
        .iter()
        .filter_map(|(file, text)| {
            let t = parse_file(text).ok()?;
            let have = dir.as_ref().and_then(|d| fs::read_to_string(d.join(file)).ok());
            let found = which(&home(&t.command[0]));
            let other_program = match &found {
                Some(p) if !is_right_program(p, &t) => p.to_string_lossy().to_string(),
                _ => String::new(),
            };
            Some(LibTool {
                file: file.to_string(),
                name: t.name.clone(),
                takes: t.takes.clone(),
                about: t.about.clone(),
                command: t.shown(),
                install: t.install.clone(),
                homepage: t.homepage.clone(),
                sends: t.sends.clone(),
                keys: t.keys().into_iter().map(|k| { let set = saved.contains(&k); (k, set) }).collect(),
                installed: found.is_some() && other_program.is_empty(),
                other_program,
                added: match have {
                    None => String::new(),
                    Some(h) if h == *text => "same".into(),
                    Some(_) => "edited".into(),
                },
            })
        })
        .collect()
}

/// A tool file with `check` names a program others share a name with: ask it what it is.
pub fn is_right_program(program: &std::path::Path, t: &crate::custom::ToolFile) -> bool {
    t.check.is_empty() || says(program, &t.check, &t.check_output)
}

/// Does the program say it is the right one? (Its version output contains `text`.)
fn says(program: &std::path::Path, args: &[String], text: &str) -> bool {
    let mut c = std::process::Command::new(program);
    c.args(args).stdin(std::process::Stdio::null()).env("PATH", crate::platform::path_env());
    match c.output() {
        Ok(o) => {
            let all = format!("{}{}", String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr));
            all.to_lowercase().contains(&text.to_lowercase())
        }
        Err(_) => false,
    }
}

/// A tool's own page, as written in a library file (so the app may open it).
pub fn is_homepage(url: &str) -> bool {
    url.starts_with("https://") && TOOLS.iter().filter_map(|(_, t)| parse_file(t).ok()).any(|t| t.homepage == url)
}

/// Copy a library file (and its script) into the tools folder and approve it.
/// A file of that name the user changed is left alone, unless `replace`: then it is kept
/// next to it as `<name>.toml.old` (which the app does not read).
pub fn add(file: &str, replace: bool) -> Result<(), String> {
    let (_, text) = TOOLS.iter().find(|(f, _)| *f == file).ok_or("No such tool in the library")?;
    let dir = custom::dir().ok_or("no config folder")?;
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let dest = dir.join(file);
    if let Ok(have) = fs::read_to_string(&dest) {
        if have != *text {
            if !replace {
                return Err(format!("{} exists and was changed: rename or delete it first", dest.display()));
            }
            fs::write(dir.join(format!("{file}.old")), have).map_err(|e| e.to_string())?;
        }
    }
    let stem = file.trim_end_matches(".toml");
    for (s, body) in SCRIPTS.iter().filter(|(s, _)| s.split('.').next() == Some(stem)) {
        let p = dir.join(s);
        if !p.exists() {
            fs::write(&p, body).map_err(|e| e.to_string())?;
        }
    }
    if !dir.join("README.txt").exists() {
        let _ = fs::write(dir.join("README.txt"), custom::README);
    }
    fs::write(&dest, text).map_err(|e| e.to_string())?;
    custom::trust(&format!("x:{stem}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[cfg(unix)]
    fn tells_programs_apart() {
        let sh = which("sh").expect("sh");
        assert!(says(&sh, &["-c".into(), "echo ProjectDiscovery httpx v1".into()], "projectdiscovery"));
        assert!(!says(&sh, &["-c".into(), "echo Usage: httpx URL".into()], "projectdiscovery"));
    }

    #[test]
    fn every_library_file_is_valid() {
        for (f, text) in TOOLS {
            let t = parse_file(text).unwrap_or_else(|e| panic!("{f}: {e}"));
            assert!(!t.about.is_empty(), "{f}: no about");
            assert!(!t.install.is_empty(), "{f}: no install hint");
            assert!(t.command.iter().all(|a| !a.contains("~/.config")), "{f}: use {{tools}}, not a Linux path");
            assert!(t.keys().iter().all(|k| crate::keys::KNOWN.iter().any(|(n, _, _)| n == k)), "{f}: unknown key");
        }
        let names: std::collections::HashSet<_> = TOOLS.iter().map(|(f, _)| *f).collect();
        assert_eq!(names.len(), TOOLS.len());
    }
}
