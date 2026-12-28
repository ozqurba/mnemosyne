//! Setting up the browser extension: its files, and the host manifest that lets the browser
//! start `mnemosyne` as its native messaging host (a file in the browser's folder, or a
//! registry key on Windows). Only the Mnemosyne extension's id is allowed in it.

use crate::bridge::{CHROMIUM_ID, FIREFOX_ID, HOST_NAME};
use serde::Serialize;
use std::fs;
use std::path::{Path, PathBuf};

const FILES: &[(&str, &str)] = &[
    ("popup.html", include_str!("../../extension/popup.html")),
    ("popup.css", include_str!("../../extension/popup.css")),
    ("popup.js", include_str!("../../extension/popup.js")),
    ("reader.js", include_str!("../../extension/reader.js")),
];
const ICONS: &[(&str, &[u8])] = &[("icons/32.png", include_bytes!("../../extension/icons/32.png")), ("icons/128.png", include_bytes!("../../extension/icons/128.png"))];
const MANIFEST_FIREFOX: &str = include_str!("../../extension/manifest.firefox.json");
const MANIFEST_CHROMIUM: &str = include_str!("../../extension/manifest.chromium.json");

/// Browsers the extension can be set up for: (browser id as in browser.rs, Firefox kind?).
const TARGETS: &[(&str, bool)] = &[("firefox", true), ("librewolf", true), ("chromium", false), ("chrome", false), ("brave", false), ("vivaldi", false), ("edge", false)];

#[derive(Serialize)]
pub struct Target {
    pub id: String,
    pub name: String,
    pub firefox: bool,
    /// The browser was found on this computer.
    pub found: bool,
    /// Installed as a Flatpak: its sandbox keeps it from starting Mnemosyne.
    pub flatpak: bool,
    /// The host manifest is there and points at this Mnemosyne.
    pub ready: bool,
    /// Where the extension's files are (after Set up).
    pub ext_dir: String,
}

fn home() -> PathBuf {
    dirs::home_dir().unwrap_or_default()
}

/// Folder for the host manifest (Linux and macOS). None on Windows (registry).
fn host_dir(id: &str) -> Option<PathBuf> {
    let h = home();
    if cfg!(windows) {
        return None;
    }
    let mac = cfg!(target_os = "macos");
    let sup = h.join("Library/Application Support");
    let cfg = h.join(".config");
    Some(match (id, mac) {
        ("firefox", false) => h.join(".mozilla/native-messaging-hosts"),
        ("firefox", true) => sup.join("Mozilla/NativeMessagingHosts"),
        ("librewolf", false) => h.join(".librewolf/native-messaging-hosts"),
        ("librewolf", true) => sup.join("LibreWolf/NativeMessagingHosts"),
        ("chromium", false) => cfg.join("chromium/NativeMessagingHosts"),
        ("chromium", true) => sup.join("Chromium/NativeMessagingHosts"),
        ("chrome", false) => cfg.join("google-chrome/NativeMessagingHosts"),
        ("chrome", true) => sup.join("Google/Chrome/NativeMessagingHosts"),
        ("brave", false) => cfg.join("BraveSoftware/Brave-Browser/NativeMessagingHosts"),
        ("brave", true) => sup.join("BraveSoftware/Brave-Browser/NativeMessagingHosts"),
        ("vivaldi", false) => cfg.join("vivaldi/NativeMessagingHosts"),
        ("vivaldi", true) => sup.join("Vivaldi/NativeMessagingHosts"),
        ("edge", false) => cfg.join("microsoft-edge/NativeMessagingHosts"),
        ("edge", true) => sup.join("Microsoft Edge/NativeMessagingHosts"),
        _ => return None,
    })
}

/// Windows: registry key that points at the host manifest.
fn reg_key(id: &str) -> Option<String> {
    let base = match id {
        "firefox" | "librewolf" => r"Software\Mozilla",
        "chromium" => r"Software\Chromium",
        "edge" => r"Software\Microsoft\Edge",
        "chrome" | "brave" | "vivaldi" => r"Software\Google\Chrome",
        _ => return None,
    };
    Some(format!(r"HKCU\{base}\NativeMessagingHosts\{HOST_NAME}"))
}

fn data_dir() -> PathBuf {
    dirs::data_dir().unwrap_or_else(home).join("mnemosyne")
}

fn ext_dir(firefox: bool) -> PathBuf {
    data_dir().join("extension").join(if firefox { "firefox" } else { "chromium" })
}

fn manifest_path(id: &str) -> PathBuf {
    match host_dir(id) {
        Some(d) => d.join(format!("{HOST_NAME}.json")),
        None => data_dir().join("native-hosts").join(format!("{id}.json")),
    }
}

pub fn host_manifest(exe: &Path, firefox: bool) -> serde_json::Value {
    let mut m = serde_json::json!({
        "name": HOST_NAME,
        "description": "Mnemosyne detective board: lets its browser extension read and send to your cases",
        "path": exe.to_string_lossy(),
        "type": "stdio",
    });
    if firefox {
        m["allowed_extensions"] = serde_json::json!([FIREFOX_ID]);
    } else {
        m["allowed_origins"] = serde_json::json!([format!("chrome-extension://{CHROMIUM_ID}/")]);
    }
    m
}

fn exe() -> Result<PathBuf, String> {
    std::env::current_exe().map_err(|e| e.to_string())
}

pub fn targets() -> Vec<Target> {
    let found = crate::browser::list();
    let me = exe().ok();
    TARGETS
        .iter()
        .map(|(id, firefox)| {
            let b = found.iter().find(|b| b.id == *id);
            let ready = fs::read_to_string(manifest_path(id))
                .ok()
                .and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok())
                .is_some_and(|m| me.as_ref().is_some_and(|e| m["path"] == e.to_string_lossy().as_ref()))
                && ext_dir(*firefox).join("manifest.json").exists();
            Target {
                id: id.to_string(),
                name: b.map(|b| b.name.clone()).unwrap_or_else(|| id.to_string()),
                firefox: *firefox,
                found: b.is_some(),
                flatpak: b.is_some_and(|b| b.path.contains("/flatpak/")),
                ready,
                ext_dir: ext_dir(*firefox).to_string_lossy().into(),
            }
        })
        .collect()
}

/// Write the extension's files into `dir`, with the right manifest.
pub fn write_extension(dir: &Path, firefox: bool) -> Result<(), String> {
    fs::create_dir_all(dir.join("icons")).map_err(|e| e.to_string())?;
    for (name, text) in FILES {
        fs::write(dir.join(name), text).map_err(|e| e.to_string())?;
    }
    for (name, bytes) in ICONS {
        fs::write(dir.join(name), bytes).map_err(|e| e.to_string())?;
    }
    fs::write(dir.join("manifest.json"), if firefox { MANIFEST_FIREFOX } else { MANIFEST_CHROMIUM }).map_err(|e| e.to_string())
}

/// Set up one browser; returns the extension folder.
pub fn setup(id: &str) -> Result<String, String> {
    let (_, firefox) = TARGETS.iter().find(|(t, _)| *t == id).ok_or("Not a browser the extension works in")?;
    let dir = ext_dir(*firefox);
    write_extension(&dir, *firefox)?;
    let m = manifest_path(id);
    if let Some(p) = m.parent() {
        fs::create_dir_all(p).map_err(|e| e.to_string())?;
    }
    fs::write(&m, serde_json::to_string_pretty(&host_manifest(&exe()?, *firefox)).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
    if cfg!(windows) {
        let key = reg_key(id).ok_or("No registry key for this browser")?;
        let ok = std::process::Command::new("reg")
            .args(["add", &key, "/ve", "/t", "REG_SZ", "/d", &m.to_string_lossy(), "/f"])
            .status()
            .map(|s| s.success())
            .unwrap_or(false);
        if !ok {
            return Err(format!("Could not write the registry key {key}"));
        }
    }
    Ok(dir.to_string_lossy().into())
}

/// Undo `setup` for one browser (the extension itself is removed in the browser).
pub fn remove(id: &str) -> Result<(), String> {
    TARGETS.iter().find(|(t, _)| *t == id).ok_or("Unknown browser")?;
    let _ = fs::remove_file(manifest_path(id));
    if cfg!(windows) {
        if let Some(key) = reg_key(id) {
            let _ = std::process::Command::new("reg").args(["delete", &key, "/f"]).status();
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn manifests_and_files() {
        let f: serde_json::Value = serde_json::from_str(MANIFEST_FIREFOX).unwrap();
        let c: serde_json::Value = serde_json::from_str(MANIFEST_CHROMIUM).unwrap();
        assert_eq!(f["browser_specific_settings"]["gecko"]["id"], FIREFOX_ID);
        assert_eq!(f["version"], env!("CARGO_PKG_VERSION"));
        assert_eq!(c["version"], env!("CARGO_PKG_VERSION"));
        // The fixed key gives the fixed Chromium id the host allows.
        use base64::Engine;
        use sha2::Digest;
        let der = base64::engine::general_purpose::STANDARD.decode(c["key"].as_str().unwrap()).unwrap();
        let id: String = sha2::Sha256::digest(&der)[..16].iter().flat_map(|b| [b >> 4, b & 15]).map(|n| (b'a' + n) as char).collect();
        assert_eq!(id, CHROMIUM_ID);
        for m in [&f, &c] {
            let perms: Vec<&str> = m["permissions"].as_array().unwrap().iter().map(|p| p.as_str().unwrap()).collect();
            assert_eq!(perms, ["activeTab", "scripting", "nativeMessaging", "storage"], "no access to sites beyond the tab clicked on");
            assert!(m.get("host_permissions").is_none() && m.get("content_scripts").is_none());
        }
        let hm = host_manifest(Path::new("/x/mnemosyne"), false);
        assert_eq!(hm["allowed_origins"][0], format!("chrome-extension://{CHROMIUM_ID}/"));
        assert_eq!(host_manifest(Path::new("/x/mnemosyne"), true)["allowed_extensions"][0], FIREFOX_ID);
        let d = tempfile::tempdir().unwrap();
        write_extension(d.path(), true).unwrap();
        assert!(d.path().join("manifest.json").exists() && d.path().join("icons/128.png").exists());
        assert!(crate::bridge::is_host_call(&["m".into(), format!("chrome-extension://{CHROMIUM_ID}/")]));
    }
}
