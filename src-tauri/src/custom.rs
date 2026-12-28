//! Tools the user adds: one TOML file each in ~/.config/mnemosyne/tools/.
//!
//! ```toml
//! name = "nmap"
//! takes = ["IP", "Host", "Domain"]
//! command = ["nmap", "-sV", "--top-ports", "100", "-oX", "-", "{value}"]
//! output = "nmap-xml"          # text | lines | json | json-fields | nmap-xml
//! ```
//!
//! A file runs only after the user approved it; changing the file asks again.
//! The value always goes in as one argument, never through a shell.

use crate::adapters::{which, Plan, ToolInfo, KINDS};
use crate::import::{domain_or_host, extract_text, key, Batch};
use regex::Regex;
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

#[derive(Deserialize, Clone, Debug)]
#[serde(deny_unknown_fields)]
pub struct ToolFile {
    pub name: String,
    /// Node types it runs on.
    pub takes: Vec<String>,
    /// Program and arguments; `{value}` is replaced by the node's value.
    #[serde(default)]
    pub command: Vec<String>,
    /// A web API call made with curl instead of a command (keys go to curl on its input).
    #[serde(default)]
    pub request: Option<Request>,
    /// Environment for the program; `{key:name}` is a key from the key store.
    #[serde(default)]
    pub env: BTreeMap<String, String>,
    #[serde(default = "default_output")]
    pub output: String,
    #[serde(default)]
    pub about: String,
    /// Read this file from the run folder instead of the output, e.g. "*.json".
    #[serde(default)]
    pub file: String,
    /// Label of the link from the node to what was found. Empty: no links.
    #[serde(default)]
    pub link: Option<String>,
    /// For output = "lines": what to pick out of each line.
    #[serde(default)]
    pub lines: Vec<LineRule>,
    /// For output = "json-fields": keys of the JSON answer ("ports", "a.b") put on the node as fields.
    #[serde(default)]
    pub fields: Vec<String>,
    /// For output = "json-fields": keys whose values become new nodes, e.g. { hostnames = "Host" }.
    #[serde(default)]
    pub nodes: BTreeMap<String, String>,
    /// How to install the program, shown when it is missing.
    #[serde(default)]
    pub install: String,
    /// It connects to the target itself (nmap, httpx): the app asks before every run.
    #[serde(default)]
    pub active: bool,
    /// Who sees the value when it runs ("" nobody: it works on this computer).
    #[serde(default)]
    pub sends: String,
    /// Arguments that make the program say what it is, and text that output must contain:
    /// tells a tool from another program of the same name (httpx).
    #[serde(default)]
    pub check: Vec<String>,
    #[serde(default)]
    pub check_output: String,
    /// The tool's own page.
    #[serde(default)]
    pub homepage: String,
}

#[derive(Deserialize, Clone, Debug)]
#[serde(deny_unknown_fields)]
pub struct Request {
    /// `{value}` (URL-encoded) and `{key:name}`.
    pub url: String,
    #[serde(default = "get")]
    pub method: String,
    #[serde(default)]
    pub headers: BTreeMap<String, String>,
    /// Body for POST; `{value}` and `{key:name}` work here too.
    #[serde(default)]
    pub data: String,
    /// HTTP 404 means "nothing found" (HaveIBeenPwned), not an error.
    #[serde(default)]
    pub not_found_ok: bool,
}

fn get() -> String {
    "GET".into()
}

/// curl's arguments for a request; the rest comes on its input (see `curl_config`).
const CURL: [&str; 6] = ["curl", "-sS", "--max-time", "60", "--config", "-"];
/// curl prints this after the answer, so the HTTP status can be read.
const STATUS_MARK: &str = "<<mnemosyne-http-status>>";

#[derive(Deserialize, Clone, Debug)]
#[serde(deny_unknown_fields)]
pub struct LineRule {
    /// Regex. The group named `value` (or else group 1) is the node; other named groups become fields.
    /// With type = "this", every named group becomes a field of the node the tool ran on.
    pub pattern: String,
    #[serde(rename = "type")]
    pub kind: String,
    #[serde(default)]
    pub link: Option<String>,
}

fn default_output() -> String {
    "text".into()
}

const OUTPUTS: [&str; 5] = ["text", "lines", "json", "json-fields", "nmap-xml"];

pub const README: &str = "Mnemosyne tools folder

Each .toml file here adds a button under \"Run a tool\". Example:

    name = \"nmap\"
    takes = [\"IP\", \"Host\", \"Domain\"]
    command = [\"nmap\", \"-sV\", \"--top-ports\", \"100\", \"-oX\", \"-\", \"{value}\"]
    output = \"nmap-xml\"
    about = \"Open ports and services (top 100)\"

output:
  text      pick domains, IPs, emails, URLs, hashes... out of the output
  lines     your own regexes, one [[lines]] block each (pattern, type, link)
  json      the tool prints Mnemosyne JSON (same as mnemo push)
  json-fields  any JSON object: fields = [\"ports\", \"org\"] go on the node,
            nodes = { hostnames = \"Host\" } become new nodes
  nmap-xml  nmap -oX output: IPs, names, open ports and services

In command, {value} is the node's value and {tools} this folder (for scripts
kept next to their .toml file). A [[lines]] block with type = \"this\" puts its
named groups on the node itself as fields.

Optional: about, install (how to get the program), homepage, sends (who sees
the value: a website, or the target itself), active = true (it connects to the
target: asked before every run), file = \"*.json\"
(read a file the tool writes instead of its output), link = \"label\" (link
from the node to what was found; \"\" for none).

Ready-made files: \"+ Your tools\" in the left panel, then the library.

A new or changed file asks for your OK before it runs. More examples:
https://github.com/ozqurba/mnemosyne/tree/main/examples/tools
";

pub fn dir() -> Option<PathBuf> {
    dirs::config_dir().map(|d| d.join("mnemosyne").join("tools"))
}

fn trust_path() -> Option<PathBuf> {
    dirs::config_dir().map(|d| d.join("mnemosyne").join("trusted.json"))
}

pub fn parse_file(text: &str) -> Result<ToolFile, String> {
    let t: ToolFile = toml::from_str(text).map_err(|e| e.to_string().trim().to_string())?;
    if t.name.trim().is_empty() {
        return Err("name is empty".into());
    }
    let mut t = t;
    if let Some(r) = &t.request {
        if !t.command.is_empty() {
            return Err("use either command or [request], not both".into());
        }
        if !(r.url.starts_with("https://") || r.url.starts_with("http://")) {
            return Err("request url must start with https://".into());
        }
        if !format!("{}{}", r.url, r.data).contains("{value}") {
            return Err("request needs {value} in its url or data".into());
        }
        if !["GET", "POST"].contains(&r.method.as_str()) {
            return Err("request method must be GET or POST".into());
        }
        t.command = CURL.iter().map(|s| s.to_string()).collect();
    }
    for name in t.request.iter().flat_map(|r| [r.url.clone(), r.data.clone()].into_iter().chain(r.headers.values().cloned())).chain(t.env.values().cloned()).flat_map(|v| crate::keys::names_in(&v)) {
        if !crate::keys::valid_name(&name) {
            return Err(format!("bad key name {{key:{name}}}: use a-z, 0-9, - and _"));
        }
    }
    if t.command.iter().any(|a| a.contains("{key:")) {
        return Err("keys may not go in command (others can see it): use env = { NAME = \"{key:name}\" }".into());
    }
    for k in t.env.keys() {
        if k.is_empty() || !k.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
            return Err(format!("bad environment name {k:?}"));
        }
    }
    match t.command.first() {
        None => return Err("command is empty (or add a [request])".into()),
        Some(p) if p.trim().is_empty() || p.contains("{value}") => return Err("the first word of command must be the program".into()),
        _ => {}
    }
    if t.request.is_none() && !t.command.iter().any(|a| a.contains("{value}")) {
        return Err("command needs {value} where the node's value goes".into());
    }
    if !OUTPUTS.contains(&t.output.as_str()) {
        return Err(format!("output must be one of: {}", OUTPUTS.join(", ")));
    }
    if t.takes.is_empty() {
        return Err("takes is empty".into());
    }
    for k in t.takes.iter().chain(t.lines.iter().map(|r| &r.kind).filter(|k| *k != "this")).chain(t.nodes.values()) {
        if !KINDS.contains(&k.as_str()) {
            return Err(format!("unknown node type \"{k}\" (use one of: {})", KINDS.join(", ")));
        }
    }
    if t.output == "lines" && t.lines.is_empty() {
        return Err("output = \"lines\" needs at least one [[lines]] block".into());
    }
    for r in &t.lines {
        Regex::new(&r.pattern).map_err(|e| format!("pattern {:?}: {e}", r.pattern))?;
    }
    if t.output == "json-fields" && t.fields.is_empty() && t.nodes.is_empty() {
        return Err("output = \"json-fields\" needs fields = [...] or nodes = { ... }".into());
    }
    Ok(t)
}

impl ToolFile {
    /// The command as the user sees it; keys stay as {key:name}.
    pub fn shown(&self) -> String {
        match &self.request {
            Some(r) => {
                let mut s = format!("curl {} {}", r.method, r.url);
                for (k, v) in &r.headers {
                    s.push_str(&format!(" -H '{k}: {v}'"));
                }
                if !r.data.is_empty() {
                    s.push_str(&format!(" -d '{}'", r.data));
                }
                s
            }
            None => display(&self.command),
        }
    }

    /// Names of the keys it needs.
    pub fn keys(&self) -> Vec<String> {
        let mut texts: Vec<String> = self.env.values().cloned().collect();
        if let Some(r) = &self.request {
            texts.push(r.url.clone());
            texts.push(r.data.clone());
            texts.extend(r.headers.values().cloned());
        }
        let mut out: Vec<String> = vec![];
        for n in texts.iter().flat_map(|t| crate::keys::names_in(t)) {
            if !out.contains(&n) {
                out.push(n);
            }
        }
        out
    }
}

/// Percent-encode a value for a URL (everything but letters, digits and -._~).
pub fn url_encode(s: &str) -> String {
    s.bytes()
        .map(|b| if b.is_ascii_alphanumeric() || b"-._~".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") })
        .collect()
}

fn curl_quote(s: &str) -> String {
    format!("\"{}\"", s.replace('\\', "\\\\").replace('"', "\\\""))
}

/// curl's config, given on its input: the URL, headers and body with the value and keys in.
pub fn curl_config(r: &Request, value: &str, get_key: &dyn Fn(&str) -> Result<String, String>) -> Result<String, String> {
    let enc_key = |n: &str| get_key(n).map(|k| url_encode(&k));
    let url = crate::keys::fill(&r.url.replace("{value}", &url_encode(value)), &enc_key)?;
    let mut c = format!("url = {}\n", curl_quote(&url));
    if r.method != "GET" {
        c.push_str(&format!("request = {}\n", curl_quote(&r.method)));
    }
    c.push_str(&format!("user-agent = {}\n", curl_quote(concat!("Mnemosyne/", env!("CARGO_PKG_VERSION")))));
    for (k, v) in &r.headers {
        let v = crate::keys::fill(&v.replace("{value}", value), get_key)?;
        if k.contains(['\r', '\n', ':']) || v.contains(['\r', '\n']) {
            return Err("A header may not hold a line break".into());
        }
        c.push_str(&format!("header = {}\n", curl_quote(&format!("{k}: {v}"))));
    }
    if !r.data.is_empty() {
        let d = crate::keys::fill(&r.data.replace("{value}", value), get_key)?;
        c.push_str(&format!("data = {}\n", curl_quote(&d)));
    }
    c.push_str(&format!("write-out = {}\n", curl_quote(&format!("\\n{STATUS_MARK} %{{http_code}}\\n"))));
    Ok(c)
}

/// A short, readable reason for a failed web request (APIs answer in JSON or HTML).
fn http_error(t: &ToolFile, code: u16, body: &str) -> String {
    let text = serde_json::from_str::<serde_json::Value>(body.trim())
        .ok()
        .and_then(|j| ["error", "message", "detail", "errors"].iter().find_map(|k| j.get(*k).map(json_text)))
        .unwrap_or_else(|| {
            let no_tags = Regex::new(r"(?s)<head.*?</head>|<[^>]+>").map(|re| re.replace_all(body, " ").to_string()).unwrap_or_default();
            no_tags.split_whitespace().collect::<Vec<_>>().join(" ")
        });
    let short: String = text.chars().take(160).collect();
    let why = match code {
        401 | 403 if !t.keys().is_empty() => format!(" (the key was refused: check it under Keys{})", if code == 403 { ", or your plan's limits" } else { "" }),
        429 => " (too many requests: wait, or your plan's limit is reached)".into(),
        _ => String::new(),
    };
    format!("{} answered HTTP {code}{why}{}{short}", t.name, if short.is_empty() { "" } else { ": " })
}

/// Split curl's output into the answer and its HTTP status.
pub fn split_status(out: &str) -> (String, Option<u16>) {
    match out.rfind(STATUS_MARK) {
        Some(i) => {
            let code = out[i + STATUS_MARK.len()..].trim().parse().ok();
            (out[..i].trim_end().to_string(), code)
        }
        None => (out.to_string(), None),
    }
}

/// `~/` at the start of a word means the home folder (there is no shell to do it);
/// `{tools}` is the tools folder, wherever the system keeps it.
pub fn home(word: &str) -> String {
    let word = match dir() {
        Some(d) if word.contains("{tools}") => word.replace("{tools}", &d.to_string_lossy()),
        _ => word.to_string(),
    };
    match (word.strip_prefix("~/"), dirs::home_dir()) {
        (Some(rest), Some(h)) => h.join(rest).to_string_lossy().to_string(),
        _ => word,
    }
}

fn path_of(id: &str) -> Result<PathBuf, String> {
    let stem = id.strip_prefix("x:").ok_or("not a custom tool")?;
    if stem.is_empty() || stem.contains('/') || stem.contains("..") {
        return Err("bad tool id".into());
    }
    Ok(dir().ok_or("no config folder")?.join(format!("{stem}.toml")))
}

fn load(id: &str) -> Result<(PathBuf, ToolFile), String> {
    let p = path_of(id)?;
    let text = fs::read_to_string(&p).map_err(|e| format!("{}: {e}", p.display()))?;
    Ok((p, parse_file(&text)?))
}

fn digest(path: &Path) -> String {
    let bytes = fs::read(path).unwrap_or_default();
    Sha256::digest(&bytes).iter().map(|b| format!("{b:02x}")).collect()
}

fn trusted_map() -> BTreeMap<String, String> {
    trust_path()
        .and_then(|p| fs::read_to_string(p).ok())
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or_default()
}

fn is_trusted(path: &Path) -> bool {
    trusted_map().get(&path.to_string_lossy().to_string()) == Some(&digest(path))
}

/// Remember that the user approved this file as it is now.
pub fn trust(id: &str) -> Result<(), String> {
    let (p, _) = load(id)?;
    let mut m = trusted_map();
    m.insert(p.to_string_lossy().to_string(), digest(&p));
    let tp = trust_path().ok_or("no config folder")?;
    if let Some(d) = tp.parent() {
        fs::create_dir_all(d).map_err(|e| e.to_string())?;
    }
    fs::write(tp, serde_json::to_string_pretty(&m).map_err(|e| e.to_string())?).map_err(|e| e.to_string())
}

/// Shown to the user before they approve a file.
fn display(cmd: &[String]) -> String {
    cmd.iter()
        .map(|a| if a.is_empty() || a.contains(char::is_whitespace) { format!("'{a}'") } else { a.clone() })
        .collect::<Vec<_>>()
        .join(" ")
}

pub fn list() -> Vec<ToolInfo> {
    let Some(d) = dir() else { return vec![] };
    let Ok(rd) = fs::read_dir(&d) else { return vec![] };
    let mut files: Vec<PathBuf> = rd
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.extension().map(|x| x == "toml").unwrap_or(false))
        .collect();
    files.sort();
    files
        .into_iter()
        .map(|p| {
            let stem = p.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
            let file = p.to_string_lossy().to_string();
            match fs::read_to_string(&p).map_err(|e| e.to_string()).and_then(|t| parse_file(&t)) {
                Ok(t) => ToolInfo {
                    id: format!("x:{stem}"),
                    available: which(&home(&t.command[0])).is_some_and(|p| crate::library::is_right_program(&p, &t)),
                    about: if t.about.is_empty() { t.shown() } else { t.about.clone() },
                    name: t.name.clone(),
                    accepts: t.takes.clone(),
                    custom: true,
                    trusted: is_trusted(&p),
                    command: t.shown(),
                    file,
                    error: String::new(),
                    active: t.active,
                },
                Err(e) => ToolInfo {
                    id: format!("x:{stem}"),
                    name: stem,
                    accepts: vec![],
                    available: false,
                    about: String::new(),
                    custom: true,
                    trusted: false,
                    command: String::new(),
                    file,
                    error: e,
                    active: false,
                },
            }
        })
        .collect()
}

pub fn plan(id: &str, value: &str) -> Result<Plan, String> {
    let (p, t) = load(id)?;
    if !is_trusted(&p) {
        return Err(format!("{} changed or is new: approve it first", p.display()));
    }
    let program = which(&home(&t.command[0]))
        .ok_or_else(|| format!("{} is not installed or not in PATH", t.command[0]))?
        .to_string_lossy()
        .to_string();
    let env = t
        .env
        .iter()
        .map(|(k, v)| crate::keys::fill(&home(v).replace("{value}", value), &crate::keys::get).map(|v| (k.clone(), v)))
        .collect::<Result<Vec<_>, _>>()?;
    if let Some(r) = &t.request {
        let stdin = curl_config(r, value, &crate::keys::get)?;
        let shown = t.shown().replace("{value}", value);
        return Ok(Plan { program, args: CURL[1..].iter().map(|s| s.to_string()).collect(), name: t.name.clone(), stdin: Some(stdin), env, shown: Some(shown) });
    }
    let args = t.command[1..].iter().map(|a| home(a).replace("{value}", value)).collect();
    Ok(Plan { program, args, name: t.name, stdin: None, env, shown: None })
}

/// Newest file in the run folder that matches a simple `*` pattern.
fn find(dir: &Path, pattern: &str) -> Result<PathBuf, String> {
    let re = Regex::new(&format!("^{}$", regex::escape(pattern).replace(r"\*", ".*"))).map_err(|e| e.to_string())?;
    let mut hits: Vec<PathBuf> = fs::read_dir(dir)
        .map_err(|e| e.to_string())?
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.file_name().map(|n| re.is_match(&n.to_string_lossy())).unwrap_or(false))
        .filter(|p| !["stdout.txt", "stderr.txt", "command.txt"].contains(&p.file_name().unwrap().to_string_lossy().as_ref()))
        .collect();
    hits.sort_by_key(|p| fs::metadata(p).and_then(|m| m.modified()).ok());
    hits.pop().ok_or_else(|| format!("The tool wrote no file matching {pattern}"))
}

pub fn parse(id: &str, kind: &str, value: &str, run_dir: &Path, stdout: &str, detail: &str) -> Result<Batch, String> {
    let (_, t) = load(id)?;
    let text = if t.file.is_empty() {
        stdout.to_string()
    } else {
        fs::read_to_string(find(run_dir, &t.file)?).map_err(|e| e.to_string())?
    };
    let text = if t.request.is_some() {
        let (body, code) = split_status(&text);
        match code {
            Some(c) if c < 400 => body,
            Some(404) if t.request.as_ref().is_some_and(|r| r.not_found_ok) => String::new(),
            Some(c) => return Err(http_error(&t, c, &body)),
            None => return Err(format!("{}: no answer (network?)", t.name)),
        }
    } else {
        text
    };
    read_output(&t, kind, value, &text, detail)
}

/// Turn a tool's output into a batch, linked to the node it ran on.
pub fn read_output(t: &ToolFile, kind: &str, value: &str, text: &str, detail: &str) -> Result<Batch, String> {
    let mut b = Batch::new(&t.name, detail);
    let input = b.ent(kind, value);
    let default_link = t.link.clone().unwrap_or_else(|| t.name.clone());
    match t.output.as_str() {
        "text" => {
            let found = extract_text(text, &t.name, detail);
            for e in found.entities {
                if e.key == input || b.entities.iter().any(|x| x.key == e.key) {
                    continue;
                }
                let k = e.key.clone();
                b.entities.push(e);
                if !default_link.is_empty() {
                    b.link(&input, &k, "Relationship", &default_link);
                }
            }
            b.links.extend(found.links);
        }
        "lines" => {
            let rules: Vec<(Regex, &LineRule)> = t.lines.iter().map(|r| (Regex::new(&r.pattern).unwrap(), r)).collect();
            for line in text.lines() {
                for (re, r) in &rules {
                    for c in re.captures_iter(line) {
                        if r.kind == "this" {
                            for name in re.capture_names().flatten() {
                                if let Some(m) = c.name(name).filter(|m| !m.as_str().trim().is_empty()) {
                                    b.attr(&input, name, m.as_str().trim());
                                }
                            }
                            continue;
                        }
                        let v = c.name("value").or_else(|| c.get(1)).map(|m| m.as_str().trim()).unwrap_or("");
                        if v.is_empty() || key(&r.kind, v) == input {
                            continue;
                        }
                        let k = b.ent(&r.kind, v);
                        for name in re.capture_names().flatten().filter(|n| *n != "value") {
                            if let Some(m) = c.name(name) {
                                b.attr(&k, name, m.as_str().trim());
                            }
                        }
                        let label = r.link.clone().unwrap_or_else(|| default_link.clone());
                        if !label.is_empty() {
                            b.link(&input, &k, "Relationship", &label);
                        }
                    }
                }
            }
        }
        "json" => {
            let j = crate::inbox::from_push_json(text.trim(), &t.name, detail)?;
            for e in j.entities {
                // The node the tool ran on comes back with new fields: keep them.
                match b.entities.iter_mut().find(|x| x.key == e.key) {
                    Some(x) => {
                        for (k, v) in e.attrs {
                            x.attrs.entry(k).or_insert(v);
                        }
                        if x.label.is_empty() {
                            x.label = e.label;
                        }
                    }
                    None => b.entities.push(e),
                }
            }
            b.links.extend(j.links);
            if let Some(label) = t.link.clone().filter(|l| !l.is_empty()) {
                let keys: Vec<String> = b.entities.iter().map(|e| e.key.clone()).filter(|k| *k != input).collect();
                for k in keys {
                    b.link(&input, &k, "Relationship", &label);
                }
            }
        }
        "json-fields" => {
            let j: serde_json::Value = if text.trim().is_empty() {
                serde_json::Value::Null // nothing found (HTTP 404 with not_found_ok)
            } else {
                serde_json::from_str(text.trim())
                    .or_else(|_| text.lines().find(|l| l.trim_start().starts_with('{')).map(|l| serde_json::from_str(l.trim())).unwrap_or(Ok(serde_json::Value::Null)))
                    .map_err(|e| format!("The tool's answer is not JSON: {e}"))?
            };
            for f in &t.fields {
                // "label = a.b" names the field; else the last part of the path does.
                let (label, path) = match f.split_once('=') {
                    Some((l, p)) => (l.trim(), p.trim()),
                    None => (f.rsplit('.').find(|p| *p != "*").unwrap_or(f), f.as_str()),
                };
                let found: Vec<String> = json_all(&j, path).into_iter().map(json_text).filter(|v| !v.is_empty()).collect();
                if !found.is_empty() {
                    b.attr(&input, label, &found.join(", "));
                }
            }
            for (path, node_kind) in &t.nodes {
                let vals: Vec<String> = json_all(&j, path)
                    .into_iter()
                    .flat_map(|v| match v {
                        serde_json::Value::Array(a) => a.iter().map(json_text).collect(),
                        v => vec![json_text(v)],
                    })
                    .collect();
                for v in vals.into_iter().filter(|v| !v.is_empty()) {
                    if key(node_kind, &v) == input {
                        continue;
                    }
                    let k = b.ent(node_kind, &v);
                    if !default_link.is_empty() {
                        b.link(&input, &k, "Relationship", &default_link);
                    }
                }
            }
        }
        "nmap-xml" => read_nmap(&mut b, &input, kind, value, text)?,
        o => return Err(format!("unknown output {o}")),
    }
    let pl = |n: usize, w: &str| format!("{n} {w}{}", if n == 1 { "" } else { "s" });
    b.notes.insert(0, format!("{}, {} found", pl(b.entities.len(), "node"), pl(b.links.len(), "link")));
    Ok(b)
}

/// Every value at `a.*.b`: `*` is each item of a list (or each value of an object).
fn json_all<'a>(v: &'a serde_json::Value, path: &str) -> Vec<&'a serde_json::Value> {
    let mut cur = vec![v];
    for part in path.split('.') {
        cur = cur
            .into_iter()
            .flat_map(|v| match (part, v) {
                ("*", serde_json::Value::Array(a)) => a.iter().collect::<Vec<_>>(),
                ("*", serde_json::Value::Object(o)) => o.values().collect(),
                (_, serde_json::Value::Array(a)) => part.parse::<usize>().ok().and_then(|i| a.get(i)).into_iter().collect(),
                (_, v) => v.get(part).into_iter().collect(),
            })
            .collect();
    }
    cur.into_iter().filter(|v| !v.is_null()).collect()
}

/// A JSON value as a field: text as it is, lists joined with ", ".
fn json_text(v: &serde_json::Value) -> String {
    match v {
        serde_json::Value::Null => String::new(),
        serde_json::Value::String(s) => s.trim().to_string(),
        serde_json::Value::Array(a) => a.iter().map(json_text).filter(|s| !s.is_empty()).collect::<Vec<_>>().join(", "),
        other => other.to_string(),
    }
}

fn unescape(s: &str) -> String {
    s.replace("&quot;", "\"").replace("&apos;", "'").replace("&lt;", "<").replace("&gt;", ">").replace("&amp;", "&")
}

fn attr<'a>(tag: &'a str, name: &str) -> Option<String> {
    let at = tag.find(&format!(" {name}=\""))? + name.len() + 3;
    let end = tag[at..].find('"')? + at;
    Some(unescape(&tag[at..end]))
}

/// nmap -oX: every host that is up becomes an IP with its open ports as fields.
fn read_nmap(b: &mut Batch, input: &str, kind: &str, value: &str, xml: &str) -> Result<(), String> {
    static HOST: OnceLock<Regex> = OnceLock::new();
    static TAG: OnceLock<Regex> = OnceLock::new();
    static PORT: OnceLock<Regex> = OnceLock::new();
    let host = HOST.get_or_init(|| Regex::new(r"(?s)<host\b.*?</host>").unwrap());
    let tag = TAG.get_or_init(|| Regex::new(r"<(address|hostname|status|osmatch)\b[^>]*>").unwrap());
    let port = PORT.get_or_init(|| Regex::new(r"(?s)<port\b([^>]*)>(.*?)</port>").unwrap());
    if !xml.contains("<nmaprun") {
        return Err("No nmap XML in the output (does the command have -oX - ?)".into());
    }
    let mut up = 0;
    for h in host.find_iter(xml).map(|m| m.as_str()) {
        let tags: Vec<(&str, &str)> = tag.captures_iter(h).map(|c| (c.get(1).unwrap().as_str(), c.get(0).unwrap().as_str())).collect();
        if tags.iter().any(|(n, t)| *n == "status" && attr(t, "state").as_deref() != Some("up")) {
            continue;
        }
        let Some(addr) = tags.iter().find(|(n, t)| *n == "address" && matches!(attr(t, "addrtype").as_deref(), Some("ipv4" | "ipv6"))).and_then(|(_, t)| attr(t, "addr")) else {
            continue;
        };
        up += 1;
        let ip = if kind == "IP" && addr == value { input.to_string() } else { b.ent("IP", &addr) };
        if ip != input && matches!(kind, "Domain" | "Host") {
            b.link(input, &ip, "Network", "resolves to");
        }
        for (_, t) in tags.iter().filter(|(n, t)| *n == "hostname" && attr(t, "type").as_deref() == Some("PTR")) {
            if let Some(name) = attr(t, "name").filter(|n| n.contains('.')) {
                let hk = b.ent(domain_or_host(&name), &name);
                if hk != input {
                    b.link(&ip, &hk, "Network", "PTR record");
                }
            }
        }
        let mut open = vec![];
        for c in port.captures_iter(h) {
            let (head, body) = (c.get(1).unwrap().as_str(), c.get(2).unwrap().as_str());
            let state = body.find("<state ").and_then(|i| attr(&body[i..body[i..].find('>').map(|e| i + e).unwrap_or(body.len())], "state"));
            if state.as_deref() != Some("open") {
                continue;
            }
            let id = format!("{}/{}", attr(&format!(" {head}"), "portid").unwrap_or_default(), attr(&format!(" {head}"), "protocol").unwrap_or_default());
            let svc = body.find("<service ").map(|i| &body[i..body[i..].find('>').map(|e| i + e).unwrap_or(body.len())]);
            let words: Vec<String> = ["name", "product", "version"]
                .iter()
                .filter_map(|a| svc.and_then(|s| attr(s, a)))
                .filter(|w| !w.is_empty())
                .collect();
            let extra = svc.and_then(|s| attr(s, "extrainfo")).map(|e| format!(" ({e})")).unwrap_or_default();
            b.attr(&ip, &format!("port {id}"), &format!("{}{extra}", words.join(" ")));
            open.push(match words.first() {
                Some(w) => format!("{id} {w}"),
                None => id,
            });
        }
        if !open.is_empty() {
            b.attr(&ip, "open ports", &open.join(", "));
        }
        if let Some((_, t)) = tags.iter().find(|(n, _)| *n == "osmatch") {
            if let (Some(n), Some(a)) = (attr(t, "name"), attr(t, "accuracy")) {
                b.attr(&ip, "os guess", &format!("{n} ({a}%)"));
            }
        }
    }
    b.notes.push(format!("{up} host{} up", if up == 1 { "" } else { "s" }));
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kinds(b: &Batch) -> Vec<String> {
        b.entities.iter().map(|e| e.key.clone()).collect()
    }

    #[test]
    fn examples_are_valid() {
        // Every file in examples/tools is checked in library.rs.
        assert!(parse_file(include_str!("../../examples/tools/nmap.toml")).is_ok());
    }

    #[test]
    fn rejects_bad_files() {
        assert!(parse_file("name='x'\ntakes=['IP']\ncommand=['echo']").unwrap_err().contains("{value}"));
        assert!(parse_file("name='x'\ntakes=['Car']\ncommand=['echo','{value}']").unwrap_err().contains("Car"));
        assert!(parse_file("name='x'\ntakes=['IP']\ncommand=['{value}']").is_err());
        assert!(parse_file("name='x'\ntakes=['IP']\ncommand=['echo','{value}']\noutput='lines'").is_err());
        assert!(parse_file("name='x'\ntakes=['IP']\ncommand=['echo','{value}']\nbogus=1").is_err());
        assert!(parse_file("name='x'\ntakes=['IP']\ncommand=['echo','{value}']").is_ok());
    }

    #[test]
    fn text_and_lines() {
        let t = parse_file("name='grab'\ntakes=['Domain']\ncommand=['grab','{value}']").unwrap();
        let b = read_output(&t, "Domain", "example.org", "seen example.org at 192.0.2.7 and admin@example.org", "grab example.org").unwrap();
        assert_eq!(kinds(&b), vec!["Domain|example.org", "Email|admin@example.org", "IP|192.0.2.7"]);
        assert!(b.links.iter().all(|l| l.src == "Domain|example.org" && l.label == "grab"));

        let t = parse_file(
            "name='subs'\ntakes=['Domain']\ncommand=['subs','{value}']\noutput='lines'\nlink='subdomain'\n\
             [[lines]]\npattern='^(?P<value>[a-z0-9.-]+) \\[(?P<source>\\w+)\\]$'\ntype='Host'",
        )
        .unwrap();
        let b = read_output(&t, "Domain", "example.org", "www.example.org [crtsh]\nnoise line\nmail.example.org [dns]\n", "").unwrap();
        assert_eq!(kinds(&b), vec!["Domain|example.org", "Host|www.example.org", "Host|mail.example.org"]);
        assert_eq!(b.entities[1].attrs.get("source").map(|s| s.as_str()), Some("crtsh"));
        assert_eq!(b.links.len(), 2);
    }

    #[test]
    fn json_adds_fields_to_the_input() {
        let t = parse_file("name='loc'\ntakes=['IP']\ncommand=['loc','{value}']\noutput='json'").unwrap();
        let out = r#"{"nodes":[{"type":"IP","value":"192.0.2.1","attrs":{"lat":"52.37","lon":"4.89"}}],"links":[]}"#;
        let b = read_output(&t, "IP", "192.0.2.1", out, "").unwrap();
        assert_eq!(b.entities.len(), 1);
        assert_eq!(b.entities[0].attrs.get("lat").map(String::as_str), Some("52.37"));
    }

    #[test]
    fn json_fields_and_this() {
        let t = parse_file(include_str!("../../examples/tools/shodan-internetdb.toml")).unwrap();
        let out = r#"{"ip":"192.0.2.1","ports":[22,443],"hostnames":["a.example.org","b.example.org"],"vulns":[],"cpes":["cpe:/a:openbsd:openssh"]}"#;
        let b = read_output(&t, "IP", "192.0.2.1", out, "").unwrap();
        assert_eq!(b.entities[0].attrs.get("ports").map(String::as_str), Some("22, 443"));
        assert!(!b.entities[0].attrs.contains_key("vulns"));
        let mut k = kinds(&b);
        k.sort();
        assert_eq!(k, vec!["Host|a.example.org", "Host|b.example.org", "IP|192.0.2.1"]);
        assert_eq!(b.links.len(), 2);
        // httpx prints one JSON line among other text.
        let h = parse_file(include_str!("../../examples/tools/httpx.toml")).unwrap();
        let out = "[INF] Current httpx version\n{\"url\":\"https://example.org\",\"title\":\"Example Domain\",\"status_code\":200,\"tech\":[\"Nginx\"],\"a\":[\"192.0.2.7\"]}\n";
        let b = read_output(&h, "Domain", "example.org", out, "").unwrap();
        assert_eq!(b.entities[0].attrs.get("title").map(String::as_str), Some("Example Domain"));
        assert_eq!(b.entities[0].attrs.get("status_code").map(String::as_str), Some("200"));
        let mut k = kinds(&b);
        k.sort();
        assert_eq!(k, vec!["Domain|example.org", "IP|192.0.2.7", "URL|https://example.org"]);
        let p = parse_file(include_str!("../../examples/tools/phoneinfoga.toml")).unwrap();
        let out = "Results for local\nCountry: TR\nCarrier: Turkcell\nE164: +905321234567\n";
        let b = read_output(&p, "Phone", "+905321234567", out, "").unwrap();
        assert_eq!(b.entities.len(), 1);
        assert_eq!(b.entities[0].attrs.get("carrier").map(String::as_str), Some("Turkcell"));
        assert!(parse_file("name='x'\ntakes=['IP']\ncommand=['x','{value}']\noutput='json-fields'").is_err());
        assert!(home("{tools}/a.py").ends_with("a.py") && !home("{tools}/a.py").contains("{tools}"));
    }

    #[test]
    fn web_requests_keep_keys_out_of_sight() {
        let t = parse_file(include_str!("../../examples/tools/shodan.toml")).unwrap();
        assert_eq!(t.command[0], "curl");
        assert_eq!(t.keys(), vec!["shodan"]);
        let r = t.request.as_ref().unwrap();
        let key = |n: &str| if n == "shodan" { Ok("S3cr\"et/+key".to_string()) } else { Err("no".into()) };
        let c = curl_config(r, "192.0.2.1", &key).unwrap();
        assert!(c.contains(r#"url = "https://api.shodan.io/shodan/host/192.0.2.1?key=S3cr%22et%2F%2Bkey""#), "{c}");
        assert!(c.contains("write-out = "));
        // What is shown and saved has the name of the key, not the key.
        assert!(t.shown().contains("{key:shodan}") && !t.shown().contains("S3cr"));
        // A value cannot break out of the URL or a header.
        let vt = parse_file(include_str!("../../examples/tools/virustotal-domain.toml")).unwrap();
        let c = curl_config(vt.request.as_ref().unwrap(), "a.org/../x?y=1", &|_| Ok("k".into())).unwrap();
        assert!(c.contains("domains/a.org%2F..%2Fx%3Fy%3D1\""), "{c}");
        assert!(c.contains(r#"header = "x-apikey: k""#));
        assert!(curl_config(vt.request.as_ref().unwrap(), "a.org", &|_| Ok("k\nurl = evil".into())).is_err());
        assert!(curl_config(r, "x", &|_| Err("No key".into())).is_err());

        assert_eq!(split_status("{\"a\":1}\n<<mnemosyne-http-status>> 200\n"), ("{\"a\":1}".to_string(), Some(200)));
        assert_eq!(split_status("nothing"), ("nothing".to_string(), None));
        let e = http_error(&t, 401, "<html><head><title>401 Unauthorized</title></head><body><h1>401 Unauthorized</h1>Bad key</body></html>");
        assert_eq!(e, "Shodan answered HTTP 401 (the key was refused: check it under Keys): 401 Unauthorized Bad key");
        assert!(http_error(&t, 429, r#"{"error":"Rate limit"}"#).ends_with("reached): Rate limit"));

        let out = r#"{"ip_str":"192.0.2.1","ports":[22,443],"hostnames":["h.example.org"],"domains":["example.org"],"org":"Example","latitude":52.37,"longitude":4.89,"data":[{"product":"OpenSSH"},{"product":"nginx"}]}"#;
        let b = read_output(&t, "IP", "192.0.2.1", out, "").unwrap();
        let a = &b.entities[0].attrs;
        assert_eq!(a.get("ports").map(String::as_str), Some("22, 443"));
        assert_eq!(a.get("lat").map(String::as_str), Some("52.37"));
        assert_eq!(a.get("products").map(String::as_str), Some("OpenSSH, nginx"));
        let mut k = kinds(&b);
        k.sort();
        assert_eq!(k, vec!["Domain|example.org", "Host|h.example.org", "IP|192.0.2.1"]);

        let h = parse_file(include_str!("../../examples/tools/hibp.toml")).unwrap();
        let b = read_output(&h, "Email", "a@b.org", r#"[{"Name":"Adobe"},{"Name":"LinkedIn"}]"#, "").unwrap();
        assert_eq!(b.entities[0].attrs.get("breaches").map(String::as_str), Some("Adobe, LinkedIn"));
        let b = read_output(&h, "Email", "a@b.org", "", "").unwrap();
        assert!(b.entities[0].attrs.is_empty());
        let hu = parse_file(include_str!("../../examples/tools/hunter.toml")).unwrap();
        let b = read_output(&hu, "Domain", "b.org", r#"{"data":{"pattern":"{first}","emails":[{"value":"ada@b.org"},{"value":"bob@b.org"}]}}"#, "").unwrap();
        assert_eq!(b.entities.len(), 3);

        for bad in [
            "name='x'\ntakes=['IP']\ncommand=['x','{value}','{key:a}']",
            "name='x'\ntakes=['IP']\n[request]\nurl='file:///{value}'",
            "name='x'\ntakes=['IP']\n[request]\nurl='https://x/'",
            "name='x'\ntakes=['IP']\ncommand=['x','{value}']\n[request]\nurl='https://x/{value}'",
            "name='x'\ntakes=['IP']\ncommand=['x','{value}']\nenv={ 'A B' = '1' }",
            "name='x'\ntakes=['IP']\n[request]\nurl='https://x/{value}?k={key:../a}'",
        ] {
            assert!(parse_file(bad).is_err(), "{bad}");
        }
        assert!(parse_file("name='x'\ntakes=['IP']\ncommand=['x','{value}']\nenv={ API_KEY = '{key:shodan}' }").is_ok());
    }

    #[test]
    fn json_output() {
        let t = parse_file("name='mine'\ntakes=['Email']\ncommand=['mine','{value}']\noutput='json'\nlink='found'").unwrap();
        let out = r#"{"nodes":[{"type":"Username","value":"alice"}],"links":[]}"#;
        let b = read_output(&t, "Email", "a@example.org", out, "").unwrap();
        assert_eq!(kinds(&b), vec!["Email|a@example.org", "Username|alice"]);
        assert_eq!(b.links[0].label, "found");
    }

    #[test]
    fn nmap_xml() {
        let xml = include_str!("../tests/fixtures/nmap.xml");
        let t = parse_file("name='nmap'\ntakes=['Domain','IP']\ncommand=['nmap','-oX','-','{value}']\noutput='nmap-xml'").unwrap();
        let b = read_output(&t, "Domain", "scanme.example.org", xml, "nmap").unwrap();
        assert_eq!(kinds(&b), vec!["Domain|scanme.example.org", "IP|192.0.2.10", "Host|rev.example.net"]);
        let ip = &b.entities[1].attrs;
        assert_eq!(ip.get("open ports").map(|s| s.as_str()), Some("22/tcp ssh, 80/tcp http"));
        assert_eq!(ip.get("port 22/tcp").map(|s| s.as_str()), Some("ssh OpenSSH 9.6p1 (protocol 2.0)"));
        assert_eq!(ip.get("os guess").map(|s| s.as_str()), Some("Linux 5.0 - 5.14 (96%)"));
        assert!(b.links.iter().any(|l| l.label == "resolves to"));
        assert!(b.links.iter().any(|l| l.label == "PTR record"));
        assert!(read_output(&t, "IP", "192.0.2.1", "Starting Nmap", "").is_err());
    }
}
