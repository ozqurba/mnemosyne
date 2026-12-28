//! Open links in a browser the user picked, in a private window when it has one.
//! The page opens there, not in Mnemosyne, so the user's browser setup (VPN, profile,
//! Tor) is what the site sees.

use crate::platform::{self, which};
use serde::Serialize;
use std::path::PathBuf;
use std::process::Command;

struct Known {
    id: &'static str,
    name: &'static str,
    /// Names in PATH, then Flatpak ids, then full paths (macOS, Windows).
    programs: &'static [&'static str],
    flatpak: &'static str,
    paths: &'static [&'static str],
    /// Flag for a private window; "" when every window is private (Tor, Mullvad).
    private: &'static str,
    always_private: bool,
}

const KNOWN: &[Known] = &[
    Known { id: "firefox", name: "Firefox", programs: &["firefox"], flatpak: "org.mozilla.firefox",
        paths: &["/Applications/Firefox.app/Contents/MacOS/firefox", r"C:\Program Files\Mozilla Firefox\firefox.exe"],
        private: "--private-window", always_private: false },
    Known { id: "librewolf", name: "LibreWolf", programs: &["librewolf"], flatpak: "io.gitlab.librewolf-community",
        paths: &["/Applications/LibreWolf.app/Contents/MacOS/librewolf", r"C:\Program Files\LibreWolf\librewolf.exe"],
        private: "--private-window", always_private: false },
    Known { id: "tor", name: "Tor Browser", programs: &["torbrowser-launcher", "torbrowser", "tor-browser"], flatpak: "org.torproject.torbrowser-launcher",
        paths: &["/Applications/Tor Browser.app/Contents/MacOS/firefox"], private: "", always_private: true },
    Known { id: "mullvad", name: "Mullvad Browser", programs: &["mullvad-browser", "mullvadbrowser"], flatpak: "",
        paths: &["/Applications/Mullvad Browser.app/Contents/MacOS/firefox", r"C:\Program Files\Mullvad Browser\Browser\mullvadbrowser.exe"],
        private: "", always_private: true },
    Known { id: "brave", name: "Brave", programs: &["brave-browser", "brave"], flatpak: "com.brave.Browser",
        paths: &["/Applications/Brave Browser.app/Contents/MacOS/Brave Browser", r"C:\Program Files\BraveSoftware\Brave-Browser\Application\brave.exe"],
        private: "--incognito", always_private: false },
    Known { id: "chromium", name: "Chromium", programs: &["chromium-browser", "chromium", "ungoogled-chromium"], flatpak: "org.chromium.Chromium",
        paths: &["/Applications/Chromium.app/Contents/MacOS/Chromium"], private: "--incognito", always_private: false },
    Known { id: "chrome", name: "Google Chrome", programs: &["google-chrome", "google-chrome-stable"], flatpak: "com.google.Chrome",
        paths: &["/Applications/Google Chrome.app/Contents/MacOS/Google Chrome", r"C:\Program Files\Google\Chrome\Application\chrome.exe"],
        private: "--incognito", always_private: false },
    Known { id: "vivaldi", name: "Vivaldi", programs: &["vivaldi", "vivaldi-stable"], flatpak: "com.vivaldi.Vivaldi",
        paths: &["/Applications/Vivaldi.app/Contents/MacOS/Vivaldi"], private: "--incognito", always_private: false },
    Known { id: "edge", name: "Microsoft Edge", programs: &["microsoft-edge", "microsoft-edge-stable"], flatpak: "com.microsoft.Edge",
        paths: &["/Applications/Microsoft Edge.app/Contents/MacOS/Microsoft Edge", r"C:\Program Files (x86)\Microsoft\Edge\Application\msedge.exe"],
        private: "--inprivate", always_private: false },
];

#[derive(Serialize)]
pub struct Browser {
    pub id: String,
    pub name: String,
    /// It can open a private window (or every window is private).
    pub private: bool,
    pub always_private: bool,
    pub path: String,
}

fn flatpak_bin(app: &str) -> Option<PathBuf> {
    if app.is_empty() {
        return None;
    }
    let mut dirs = vec![PathBuf::from("/var/lib/flatpak/exports/bin")];
    if let Some(d) = dirs::data_dir() {
        dirs.insert(0, d.join("flatpak/exports/bin"));
    }
    dirs.into_iter().map(|d| d.join(app)).find(|p| p.is_file())
}

fn find(k: &Known) -> Option<PathBuf> {
    k.programs
        .iter()
        .find_map(|p| which(p))
        .or_else(|| flatpak_bin(k.flatpak))
        .or_else(|| k.paths.iter().map(PathBuf::from).find(|p| p.is_file()))
}

/// Browsers found on this computer.
pub fn list() -> Vec<Browser> {
    KNOWN
        .iter()
        .filter_map(|k| {
            find(k).map(|p| Browser {
                id: k.id.into(),
                name: k.name.into(),
                private: k.always_private || !k.private.is_empty(),
                always_private: k.always_private,
                path: p.to_string_lossy().into(),
            })
        })
        .collect()
}

/// Only web pages: a link from a tool's output must not start a program or open a file.
pub fn check_url(url: &str) -> Result<(), String> {
    let lower = url.trim().to_lowercase();
    if !(lower.starts_with("https://") || lower.starts_with("http://")) || url.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return Err(format!("Not a web address: {url}"));
    }
    Ok(())
}

/// Open `url` in browser `id` ("system" = the default browser, which may not be private).
pub fn open(url: &str, id: &str, private: bool) -> Result<(), String> {
    check_url(url)?;
    if id == "system" || id.is_empty() {
        return platform::open_url(url);
    }
    let k = KNOWN.iter().find(|k| k.id == id).ok_or("Unknown browser")?;
    let path = find(k).ok_or_else(|| format!("{} is not installed any more: pick another browser", k.name))?;
    let mut c = Command::new(&path);
    if private && !k.private.is_empty() {
        c.arg(k.private);
    }
    c.arg(url).env("PATH", platform::path_env());
    platform::spawn_detached(c, k.name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_web_pages() {
        assert!(check_url("https://github.com/ozqurex").is_ok());
        assert!(check_url("HTTP://example.org/a?b=c").is_ok());
        for bad in ["file:///etc/passwd", "javascript:alert(1)", "--new-instance", "https://a b", "ftp://x", "https://x\n-y"] {
            assert!(check_url(bad).is_err(), "{bad}");
        }
        assert!(open("file:///etc/passwd", "firefox", true).is_err());
        assert!(open("https://example.org", "nope", true).is_err());
        let ids: std::collections::HashSet<_> = KNOWN.iter().map(|k| k.id).collect();
        assert_eq!(ids.len(), KNOWN.len());
    }
}
