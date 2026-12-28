//! API keys the user brings (Shodan, VirusTotal…). The values live in the system's key store
//! (Secret Service on Linux: KWallet, GNOME Keyring, KeePassXC; Keychain on macOS; Credential
//! Manager on Windows), never in a file, a case or an export. Only their names are written to
//! ~/.config/mnemosyne/keys.json, so the app can list them. A value leaves this module only to
//! be handed to a tool run, as an environment variable or curl's config on stdin.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs;
use std::path::PathBuf;

const SERVICE: &str = "mnemosyne";

/// Services the library's tools use: where to get a key.
pub const KNOWN: &[(&str, &str, &str)] = &[
    ("shodan", "Shodan", "https://account.shodan.io"),
    ("virustotal", "VirusTotal", "https://www.virustotal.com/gui/my-apikey"),
    ("hunter", "Hunter.io", "https://hunter.io/api-keys"),
    ("hibp", "Have I Been Pwned", "https://haveibeenpwned.com/API/Key"),
    ("securitytrails", "SecurityTrails", "https://securitytrails.com/app/account/credentials"),
    ("abuseipdb", "AbuseIPDB", "https://www.abuseipdb.com/account/api"),
    ("greynoise", "GreyNoise", "https://viz.greynoise.io/account/api-key"),
];

#[derive(Serialize, Deserialize, Default)]
struct Index {
    /// name -> when it was saved (UTC); the value is not here.
    keys: BTreeMap<String, String>,
}

#[derive(Serialize)]
pub struct KeyInfo {
    pub name: String,
    pub title: String,
    pub get_url: String,
    pub set: bool,
    pub saved: String,
    /// The last 4 characters, to tell two keys apart. Empty when not set.
    pub hint: String,
}

fn index_path() -> Option<PathBuf> {
    dirs::config_dir().map(|d| d.join("mnemosyne").join("keys.json"))
}

fn read_index() -> Index {
    index_path().and_then(|p| fs::read_to_string(p).ok()).and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
}

fn write_index(i: &Index) -> Result<(), String> {
    let p = index_path().ok_or("no config folder")?;
    if let Some(d) = p.parent() {
        fs::create_dir_all(d).map_err(|e| e.to_string())?;
    }
    fs::write(p, serde_json::to_string_pretty(i).map_err(|e| e.to_string())?).map_err(|e| e.to_string())
}

pub fn valid_name(name: &str) -> bool {
    !name.is_empty() && name.len() <= 40 && name.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-' || c == '_')
}

fn entry(name: &str) -> Result<keyring::Entry, String> {
    if !valid_name(name) {
        return Err(format!("Bad key name {name:?}: use a-z, 0-9, - and _"));
    }
    keyring::Entry::new(SERVICE, name).map_err(store_error)
}

fn store_error(e: keyring::Error) -> String {
    match e {
        keyring::Error::NoStorageAccess(_) | keyring::Error::PlatformFailure(_) => format!(
            "The system key store is not reachable ({e}). On Linux, a Secret Service is needed: KWallet, GNOME Keyring or KeePassXC with Secret Service on."
        ),
        other => other.to_string(),
    }
}

/// Read a key for a tool run.
pub fn get(name: &str) -> Result<String, String> {
    match entry(name)?.get_password() {
        Ok(v) => Ok(v),
        Err(keyring::Error::NoEntry) => Err(format!("No \"{name}\" key yet: add it under Keys (click Mnemosyne at the top left)")),
        Err(e) => Err(store_error(e)),
    }
}

pub fn set(name: &str, value: &str) -> Result<(), String> {
    let v = value.trim();
    if v.is_empty() || v.len() > 4096 || v.chars().any(|c| c.is_control()) {
        return Err("That does not look like a key".into());
    }
    entry(name)?.set_password(v).map_err(store_error)?;
    let mut i = read_index();
    i.keys.insert(name.into(), chrono::Utc::now().format("%Y-%m-%d %H:%M UTC").to_string());
    write_index(&i)
}

pub fn remove(name: &str) -> Result<(), String> {
    match entry(name)?.delete_credential() {
        Ok(()) | Err(keyring::Error::NoEntry) => {}
        Err(e) => return Err(store_error(e)),
    }
    let mut i = read_index();
    i.keys.remove(name);
    write_index(&i)
}

fn hint(v: &str) -> String {
    let tail: String = v.chars().rev().take(4).collect::<Vec<_>>().into_iter().rev().collect();
    if v.chars().count() > 8 { format!("…{tail}") } else { "set".into() }
}

/// Names saved (from the index; the store is not asked).
pub fn saved_names() -> Vec<String> {
    read_index().keys.into_keys().collect()
}

/// Known services and any other saved names. Asks the store only for saved ones.
pub fn list() -> Vec<KeyInfo> {
    let i = read_index();
    let mut out: Vec<KeyInfo> = KNOWN
        .iter()
        .map(|(n, t, u)| KeyInfo { name: (*n).into(), title: (*t).into(), get_url: (*u).into(), set: false, saved: String::new(), hint: String::new() })
        .collect();
    for n in i.keys.keys() {
        if !out.iter().any(|k| &k.name == n) {
            out.push(KeyInfo { name: n.clone(), title: n.clone(), get_url: String::new(), set: false, saved: String::new(), hint: String::new() });
        }
    }
    for k in out.iter_mut() {
        if let Some(when) = i.keys.get(&k.name) {
            k.saved = when.clone();
            match get(&k.name) {
                Ok(v) => {
                    k.set = true;
                    k.hint = hint(&v);
                }
                Err(_) => k.hint = "missing from the key store".into(),
            }
        }
    }
    out
}

/// A key's own page, so the app may open it.
pub fn is_get_url(url: &str) -> bool {
    KNOWN.iter().any(|(_, _, u)| *u == url)
}

/// `{key:name}` in a text: the names used.
pub fn names_in(text: &str) -> Vec<String> {
    let mut out = vec![];
    let mut rest = text;
    while let Some(i) = rest.find("{key:") {
        let after = &rest[i + 5..];
        match after.find('}') {
            Some(j) => {
                let n = after[..j].to_string();
                if !out.contains(&n) {
                    out.push(n);
                }
                rest = &after[j + 1..];
            }
            None => break,
        }
    }
    out
}

/// Replace `{key:name}` with values from `get`.
pub fn fill(text: &str, get: &dyn Fn(&str) -> Result<String, String>) -> Result<String, String> {
    let mut s = text.to_string();
    for n in names_in(text) {
        s = s.replace(&format!("{{key:{n}}}"), &get(&n)?);
    }
    Ok(s)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_and_filling() {
        assert_eq!(names_in("a {key:shodan} b {key:vt} {key:shodan}"), vec!["shodan", "vt"]);
        let got = fill("k={key:shodan}&x={value}", &|n| Ok(format!("<{n}>"))).unwrap();
        assert_eq!(got, "k=<shodan>&x={value}");
        assert!(fill("{key:none}", &|n| Err(format!("no {n}"))).is_err());
        assert!(valid_name("abuse-ipdb_2") && !valid_name("A") && !valid_name("../x") && !valid_name(""));
        assert_eq!(hint("abcdefghijkl"), "…ijkl");
        assert_eq!(hint("short"), "set");
        assert!(KNOWN.iter().all(|(n, _, u)| valid_name(n) && u.starts_with("https://")));
    }
}
