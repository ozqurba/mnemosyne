//! Tools the user adds: one TOML file each in ~/.config/mnemosyne/tools/.
//!
//! ```toml
//! name = "nmap"
//! takes = ["IP", "Host", "Domain"]
//! command = ["nmap", "-sV", "--top-ports", "100", "-oX", "-", "{value}"]
//! output = "nmap-xml"          # text | lines | json | nmap-xml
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
    pub command: Vec<String>,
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
}

#[derive(Deserialize, Clone, Debug)]
#[serde(deny_unknown_fields)]
pub struct LineRule {
    /// Regex. The group named `value` (or else group 1) is the node; other named groups become fields.
    pub pattern: String,
    #[serde(rename = "type")]
    pub kind: String,
    #[serde(default)]
    pub link: Option<String>,
}

fn default_output() -> String {
    "text".into()
}

const OUTPUTS: [&str; 4] = ["text", "lines", "json", "nmap-xml"];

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
  nmap-xml  nmap -oX output: IPs, names, open ports and services

Optional: about, file = \"*.json\" (read a file the tool writes instead of
its output), link = \"label\" (link from the node to what was found; \"\" for none).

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
    match t.command.first() {
        None => return Err("command is empty".into()),
        Some(p) if p.trim().is_empty() || p.contains("{value}") => return Err("the first word of command must be the program".into()),
        _ => {}
    }
    if !t.command.iter().any(|a| a.contains("{value}")) {
        return Err("command needs {value} where the node's value goes".into());
    }
    if !OUTPUTS.contains(&t.output.as_str()) {
        return Err(format!("output must be one of: {}", OUTPUTS.join(", ")));
    }
    if t.takes.is_empty() {
        return Err("takes is empty".into());
    }
    for k in t.takes.iter().chain(t.lines.iter().map(|r| &r.kind)) {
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
    Ok(t)
}

/// `~/` at the start of a word means the home folder (there is no shell to do it).
fn home(word: &str) -> String {
    match (word.strip_prefix("~/"), dirs::home_dir()) {
        (Some(rest), Some(h)) => h.join(rest).to_string_lossy().to_string(),
        _ => word.to_string(),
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
                    available: which(&home(&t.command[0])).is_some(),
                    about: if t.about.is_empty() { display(&t.command) } else { t.about.clone() },
                    name: t.name.clone(),
                    accepts: t.takes.clone(),
                    custom: true,
                    trusted: is_trusted(&p),
                    command: display(&t.command),
                    file,
                    error: String::new(),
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
    let args = t.command[1..].iter().map(|a| home(a).replace("{value}", value)).collect();
    Ok(Plan { program, args, name: t.name })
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
        "nmap-xml" => read_nmap(&mut b, &input, kind, value, text)?,
        o => return Err(format!("unknown output {o}")),
    }
    let pl = |n: usize, w: &str| format!("{n} {w}{}", if n == 1 { "" } else { "s" });
    b.notes.insert(0, format!("{}, {} found", pl(b.entities.len(), "node"), pl(b.links.len(), "link")));
    Ok(b)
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
        for (n, t) in [
            ("nmap", include_str!("../../examples/tools/nmap.toml")),
            ("subfinder", include_str!("../../examples/tools/subfinder.toml")),
            ("crtsh", include_str!("../../examples/tools/crtsh.toml")),
            ("traceroute", include_str!("../../examples/tools/traceroute.toml")),
            ("my-lookup", include_str!("../../examples/tools/my-lookup.toml")),
            ("ip-location", include_str!("../../examples/tools/ip-location.toml")),
        ] {
            parse_file(t).unwrap_or_else(|e| panic!("{n}: {e}"));
        }
        let t = parse_file(include_str!("../../examples/tools/traceroute.toml")).unwrap();
        let out = "traceroute to 192.0.2.9 (192.0.2.9), 30 hops max\n 1  192.168.1.1  0.512 ms\n 2  *\n 3  198.51.100.4  9.87 ms\n";
        let b = read_output(&t, "IP", "192.0.2.9", out, "").unwrap();
        assert_eq!(kinds(&b), vec!["IP|192.0.2.9", "IP|192.168.1.1", "IP|198.51.100.4"]);
        assert_eq!(b.entities[2].attrs.get("hop").map(|s| s.as_str()), Some("3"));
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
