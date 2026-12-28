//! Tool adapters: how to run a tool for a node, and how to read what it wrote.
//!
//! Adding a tool = one `Tool` entry in `tools()`, one arm in `command()` and one
//! parser. Every parser returns a `Batch`, which goes to the import preview.

use crate::import::{valid_ipv4, Batch};
use regex::Regex;
use serde::Serialize;
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Serialize, Clone, Debug)]
pub struct ToolInfo {
    pub id: String,
    pub name: String,
    /// Node types this tool takes as input.
    pub accepts: Vec<String>,
    pub available: bool,
    pub about: String,
    /// Added by the user (a file in the tools folder).
    pub custom: bool,
    /// Custom tools: the user approved the file as it is now.
    pub trusted: bool,
    /// Custom tools: the command, shown before approving it.
    pub command: String,
    pub file: String,
    /// Custom tools: why the file cannot be used.
    pub error: String,
}

/// What to start: program, arguments, and where the tool writes its files.
pub struct Plan {
    pub program: String,
    pub args: Vec<String>,
    /// Shown in the run list.
    pub name: String,
}

pub fn which(program: &str) -> Option<PathBuf> {
    if program.contains('/') {
        let p = PathBuf::from(program);
        return p.exists().then_some(p);
    }
    let mut dirs: Vec<PathBuf> = std::env::var_os("PATH").map(|p| std::env::split_paths(&p).collect()).unwrap_or_default();
    // Apps started from a desktop menu often miss ~/.local/bin in PATH. Put it first,
    // as runner::path_env does: a pipx install there must win over an older /usr/bin one.
    if let Some(lb) = dirs::home_dir().map(|h| h.join(".local/bin")) {
        if !dirs.contains(&lb) {
            dirs.insert(0, lb);
        }
    }
    dirs.into_iter().map(|d| d.join(program)).find(|p| p.is_file())
}

pub fn tools() -> Vec<ToolInfo> {
    let t = |id: &str, name: &str, accepts: Vec<&str>, about: &str| ToolInfo {
        id: id.into(),
        name: name.into(),
        accepts: accepts.into_iter().map(String::from).collect(),
        available: which(program_of(id)).is_some(),
        about: about.into(),
        custom: false,
        trusted: true,
        command: String::new(),
        file: String::new(),
        error: String::new(),
    };
    let mut v = vec![
        t("dig", "dig", vec!["Domain", "Host", "IP"], "DNS records: A, AAAA, MX, NS, TXT (or reverse DNS for an IP)"),
        t("whois", "whois", vec!["Domain", "Host", "IP"], "Registrar, dates, name servers; for an IP the network, ASN and owner"),
        t("sherlock", "Sherlock", vec!["Username"], "Accounts with this username on ~400 sites"),
        t("maigret", "Maigret", vec!["Username"], "Accounts with this username, with profile fields (top 500 sites)"),
        t("holehe", "Holehe", vec!["Email"], "Sites where this email is registered"),
        t("spiderfoot", "SpiderFoot", vec!["Domain", "Host", "IP", "Email", "Username"], "Passive SpiderFoot scan (slow: minutes)"),
    ];
    v.extend(crate::custom::list());
    v
}

fn program_of(id: &str) -> &'static str {
    match id {
        "dig" => "dig",
        "whois" => "whois",
        "sherlock" => "sherlock",
        "maigret" => "maigret",
        "holehe" => "holehe",
        "spiderfoot" => "spiderfoot",
        _ => "",
    }
}

pub fn plan(id: &str, kind: &str, value: &str) -> Result<Plan, String> {
    let v = value.trim();
    let v = if kind == "Username" { v.trim_start_matches('@') } else { v }.to_string();
    if v.starts_with('-') {
        return Err("A value starting with '-' would be read as an option".into());
    }
    if id.starts_with("x:") {
        return crate::custom::plan(id, &v);
    }
    let program = which(program_of(id))
        .ok_or_else(|| format!("{id} is not installed or not in PATH"))?
        .to_string_lossy()
        .to_string();
    let s = |x: &str| x.to_string();
    let args: Vec<String> = match id {
        "dig" if kind == "IP" => vec![s("+noall"), s("+answer"), s("-x"), v],
        "dig" => ["A", "AAAA", "MX", "NS", "TXT", "CNAME"]
            .iter()
            .fold(vec![s("+noall"), s("+answer")], |mut a, t| {
                a.push(v.clone());
                a.push(s(t));
                a
            }),
        "whois" => vec![v],
        "sherlock" => vec![v, s("--csv"), s("--print-found"), s("--no-color"), s("--folderoutput"), s("."), s("--timeout"), s("15")],
        "maigret" => vec![v, s("--json"), s("simple"), s("--folderoutput"), s("."), s("--no-progressbar"), s("--no-color"), s("--timeout"), s("15"), s("--top-sites"), s("500")],
        "holehe" => vec![v, s("--only-used"), s("--no-color"), s("--no-clear"), s("-C")],
        "spiderfoot" => vec![s("-s"), v, s("-u"), s("passive"), s("-o"), s("json"), s("-q")],
        _ => return Err(format!("Unknown tool {id}")),
    };
    Ok(Plan { program, args, name: id.into() })
}

/// Read a finished run. `dir` is the run's own folder (tool files land there),
/// `stdout` is everything the tool printed.
pub fn parse(id: &str, kind: &str, value: &str, dir: &Path, stdout: &str, detail: &str) -> Result<Batch, String> {
    if id.starts_with("x:") {
        return crate::custom::parse(id, kind, value, dir, stdout, detail);
    }
    let mut b = Batch::new(id, detail);
    match id {
        "dig" => parse_dig(&mut b, kind, value, stdout),
        "whois" => parse_whois(&mut b, kind, value, stdout),
        "sherlock" => {
            let f = find_file(dir, |n| n.ends_with(".csv"))?;
            parse_sherlock(&mut b, value, &fs::read_to_string(f).map_err(|e| e.to_string())?)?
        }
        "maigret" => {
            let f = find_file(dir, |n| n.starts_with("report_") && n.ends_with("_simple.json"))?;
            parse_maigret(&mut b, value, &fs::read_to_string(f).map_err(|e| e.to_string())?)?
        }
        "holehe" => {
            let f = find_file(dir, |n| n.starts_with("holehe_") && n.ends_with(".csv"))?;
            parse_holehe(&mut b, value, &fs::read_to_string(f).map_err(|e| e.to_string())?)?
        }
        "spiderfoot" => parse_spiderfoot(&mut b, kind, value, stdout),
        _ => return Err(format!("Unknown tool {id}")),
    }
    let pl = |n: usize, w: &str| format!("{n} {w}{}", if n == 1 { "" } else { "s" });
    b.notes.insert(0, format!("{}, {} found", pl(b.entities.len(), "node"), pl(b.links.len(), "link")));
    Ok(b)
}

fn find_file(dir: &Path, want: impl Fn(&str) -> bool) -> Result<PathBuf, String> {
    let mut hits: Vec<PathBuf> = fs::read_dir(dir)
        .map_err(|e| e.to_string())?
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.file_name().map(|n| want(&n.to_string_lossy())).unwrap_or(false))
        .collect();
    hits.sort();
    hits.pop().ok_or_else(|| "The tool wrote no result file (nothing found, or it failed: see the output)".into())
}

fn host_kind(v: &str) -> &'static str {
    crate::import::domain_or_host(v)
}

// ---------------- dig ----------------

pub fn parse_dig(b: &mut Batch, kind: &str, value: &str, out: &str) {
    let root_kind = if kind == "IP" { "IP" } else { kind };
    let root = b.ent(root_kind, value);
    for line in out.lines() {
        let f: Vec<&str> = line.split_whitespace().collect();
        if line.starts_with(';') || f.len() < 5 || f[2] != "IN" {
            continue;
        }
        let owner = f[0].trim_end_matches('.').to_lowercase();
        let rtype = f[3];
        let data = f[4..].join(" ");
        let from = if owner == value.trim_end_matches('.').to_lowercase() || rtype == "PTR" {
            root.clone()
        } else {
            b.ent(host_kind(&owner), &owner)
        };
        match rtype {
            "A" | "AAAA" => {
                let ip = b.ent("IP", &data);
                b.link(&from, &ip, "Network", "resolves to");
            }
            "CNAME" => {
                let t = b.ent(host_kind(&data), &data.to_lowercase());
                b.link(&from, &t, "Network", "alias of");
            }
            "MX" => {
                let host = f.last().unwrap_or(&".").trim_end_matches('.');
                if !host.is_empty() {
                    let t = b.ent("Host", &host.to_lowercase());
                    b.link(&from, &t, "Network", "MX record");
                }
            }
            "NS" => {
                let t = b.ent("Host", &data.trim_end_matches('.').to_lowercase());
                b.link(&from, &t, "Network", "NS record");
            }
            "TXT" => b.attr(&from, "txt", data.trim_matches('"')),
            "PTR" => {
                let t = b.ent(host_kind(&data), &data.trim_end_matches('.').to_lowercase());
                b.link(&from, &t, "Network", "reverse DNS");
            }
            _ => {}
        }
    }
}

// ---------------- whois ----------------

pub fn parse_whois(b: &mut Batch, kind: &str, value: &str, out: &str) {
    let root = b.ent(kind, value);
    let first = |keys: &[&str]| -> Vec<String> {
        let mut v = vec![];
        for line in out.lines() {
            let Some((k, val)) = line.trim().split_once(':') else { continue };
            let (k, val) = (k.trim().to_lowercase(), val.trim());
            if !val.is_empty() && keys.contains(&k.as_str()) && !v.iter().any(|x: &String| x.eq_ignore_ascii_case(val)) {
                v.push(val.to_string());
            }
        }
        v
    };
    for (attr, keys) in [
        ("registrar", &["registrar", "sponsoring registrar"][..]),
        ("created", &["creation date", "created", "registered on", "regdate"][..]),
        ("expires", &["registry expiry date", "expiry date", "expires", "registrar registration expiration date"][..]),
        ("updated", &["updated date", "last-modified", "last modified", "updated"][..]),
        ("status", &["domain status"][..]),
        ("netname", &["netname", "netname:"][..]),
        ("country", &["country", "registrant country"][..]),
        ("range", &["netrange", "inetnum", "inet6num"][..]),
    ] {
        let vals = first(keys);
        if !vals.is_empty() {
            let joined = vals.iter().map(|s| s.split_whitespace().next().unwrap_or("").to_string()).collect::<Vec<_>>();
            let v = if attr == "status" || attr == "range" { vals.join("; ") } else { joined.join("; ") };
            b.attr(&root, attr, if attr == "registrar" || attr == "netname" || attr == "country" { &vals[0] } else { &v });
        }
    }
    for r in first(&["registrar"]) {
        if r.eq_ignore_ascii_case("redacted for privacy") {
            continue;
        }
        let o = b.ent("Organisation", &r);
        b.link(&root, &o, "Relationship", "registered with");
    }
    // "Cloudflare, Inc. (CLOUD14)" and "Cloudflare, Inc." are the same owner.
    let handle = Regex::new(r"\s*\([A-Z0-9-]+\)$").expect("regex");
    let mut orgs: Vec<String> = vec![];
    for o in first(&["registrant organization", "orgname", "org-name", "owner", "organization"]) {
        let o = handle.replace(&o, "").trim().trim_end_matches('.').to_string();
        if !orgs.iter().any(|x| x.eq_ignore_ascii_case(&o)) {
            orgs.push(o);
        }
    }
    for org in orgs {
        if org.to_lowercase().contains("redacted") || org.to_lowercase().contains("privacy") {
            b.attr(&root, "registrant", &org);
            continue;
        }
        let o = b.ent("Organisation", &org);
        b.link(&root, &o, "Relationship", "owned by");
    }
    for ns in first(&["name server", "nserver"]) {
        let h = ns.split_whitespace().next().unwrap_or("").trim_end_matches('.').to_lowercase();
        if !h.is_empty() {
            let t = b.ent("Host", &h);
            b.link(&root, &t, "Network", "NS record");
        }
    }
    for cidr in first(&["cidr", "route", "route6"]) {
        for c in cidr.split(',') {
            let c = c.trim();
            if c.contains('/') {
                let n = b.ent("Netblock", c);
                b.link(&root, &n, "Network", "in netblock");
            }
        }
    }
    for asn in first(&["originas", "origin"]) {
        let a = asn.to_uppercase();
        let a = if a.starts_with("AS") { a } else { format!("AS{a}") };
        let n = b.ent("ASN", &a);
        b.link(&root, &n, "Network", "in ASN");
    }
    for e in first(&["registrar abuse contact email", "orgabuseemail", "abuse-mailbox", "orgtechemail"]) {
        let m = b.ent("Email", &e.to_lowercase());
        b.link(&root, &m, "Communication", "abuse contact");
    }
}

// ---------------- Sherlock / Maigret / Holehe ----------------

fn account(b: &mut Batch, from: &str, site: &str, url: &str, user: &str, rel: &str) -> String {
    let value = if url.is_empty() { format!("{site}: {user}") } else { url.to_string() };
    let a = b.ent("Account", &value);
    b.label(&a, &format!("{site}: {user}"));
    b.attr(&a, "site", site);
    if !url.is_empty() {
        b.attr(&a, "url", url);
    }
    b.link(from, &a, "Relationship", rel);
    a
}

pub fn parse_sherlock(b: &mut Batch, user: &str, csv_text: &str) -> Result<(), String> {
    let root = b.ent("Username", user);
    let mut r = csv::Reader::from_reader(csv_text.as_bytes());
    for row in r.records() {
        let row = row.map_err(|e| e.to_string())?;
        if row.get(4) != Some("Claimed") {
            continue;
        }
        let (site, url) = (row.get(1).unwrap_or(""), row.get(3).unwrap_or(""));
        let a = account(b, &root, site, url, user, "has account");
        b.attr(&a, "http_status", row.get(5).unwrap_or(""));
    }
    Ok(())
}

pub fn parse_maigret(b: &mut Batch, user: &str, json_text: &str) -> Result<(), String> {
    let root = b.ent("Username", user);
    let v: serde_json::Value = serde_json::from_str(json_text).map_err(|e| e.to_string())?;
    let Some(map) = v.as_object() else { return Ok(()) };
    for (site, d) in map {
        let url = d["url_user"].as_str().or(d["status"]["url"].as_str()).unwrap_or("");
        let a = account(b, &root, site, url, user, "has account");
        if let Some(ids) = d["status"]["ids"].as_object() {
            for (k, val) in ids {
                let s = val.as_str().map(|s| s.to_string()).unwrap_or_else(|| val.to_string());
                b.attr(&a, k, &s);
            }
        }
        if let Some(tags) = d["status"]["tags"].as_array() {
            let t: Vec<&str> = tags.iter().filter_map(|t| t.as_str()).collect();
            b.attr(&a, "tags", &t.join(", "));
        }
    }
    Ok(())
}

pub fn parse_holehe(b: &mut Batch, email: &str, csv_text: &str) -> Result<(), String> {
    let root = b.ent("Email", email);
    let mut r = csv::Reader::from_reader(csv_text.as_bytes());
    let h = r.headers().map_err(|e| e.to_string())?.clone();
    let col = |name: &str| h.iter().position(|x| x == name);
    let (ci, cd, ce, cr, cp, co) = (col("name"), col("domain"), col("exists"), col("emailrecovery"), col("phoneNumber"), col("others"));
    for row in r.records() {
        let row = row.map_err(|e| e.to_string())?;
        let get = |c: Option<usize>| c.and_then(|i| row.get(i)).unwrap_or("").to_string();
        if get(ce) != "True" {
            continue;
        }
        let site = { let d = get(cd); if d.is_empty() { get(ci) } else { d } };
        let a = account(b, &root, &site, "", email, "registered on");
        for (k, c) in [("email_recovery", cr), ("phone", cp), ("others", co)] {
            let v = get(c);
            if !v.is_empty() && v != "None" {
                b.attr(&a, k, &v);
            }
        }
    }
    Ok(())
}

// ---------------- SpiderFoot ----------------

/// SpiderFoot type -> (node type, link type, link label). Same idea as tools/sf2constellation.
fn sf_map(t: &str) -> Option<(&'static str, &'static str, &'static str)> {
    Some(match t {
        "Internet Name" | "Affiliate - Internet Name" | "Co-Hosted Site" | "Similar Domain" => ("Host", "Network", "related host"),
        "Domain Name" | "Affiliate - Domain Name" => ("Domain", "Network", "domain"),
        "Email Gateway (DNS MX Records)" => ("Host", "Network", "MX record"),
        "Name Server (DNS NS Records)" => ("Host", "Network", "NS record"),
        "IP Address" | "IPv6 Address" | "Affiliate - IP Address" => ("IP", "Network", "resolves to"),
        "Netblock Membership" | "Netblock Ownership" => ("Netblock", "Network", "in netblock"),
        "BGP AS Membership" | "BGP AS Ownership" => ("ASN", "Network", "in ASN"),
        "Country Name" | "Physical Location" => ("Location", "Location", "located in"),
        "Cloud Storage Bucket" => ("URL", "Relationship", "possible bucket (unverified)"),
        "Linked URL - Internal" | "Linked URL - External" => ("URL", "Referenced", "links to"),
        "Email Address" | "Affiliate - Email Address" => ("Email", "Communication", "email found"),
        "Username" => ("Username", "Relationship", "username found"),
        "Phone Number" => ("Phone", "Communication", "phone found"),
        "Human Name" => ("Person", "Relationship", "name found"),
        "Account on External Site" | "Social Media Presence" => ("Account", "Relationship", "account found"),
        "Company Name" => ("Organisation", "Relationship", "company found"),
        "Bitcoin Address" | "Ethereum Address" => ("Wallet", "Relationship", "wallet found"),
        "Hash" => ("Hash", "Relationship", "hash found"),
        _ => return None,
    })
}

pub fn sf_guess(v: &str) -> &'static str {
    if valid_ipv4(v) || (v.contains(':') && !v.contains('/') && !v.contains(' ')) {
        "IP"
    } else if v.contains('/') && v.chars().next().map(|c| c.is_ascii_digit()).unwrap_or(false) {
        "Netblock"
    } else if v.contains('@') {
        "Email"
    } else {
        host_kind(v)
    }
}

pub fn parse_spiderfoot(b: &mut Batch, kind: &str, value: &str, out: &str) {
    // SpiderFoot prints one record per line (`[{…},` … `{…}]`); log lines may sit between.
    let (mut read, mut bad, mut skipped) = (0, 0, 0);
    let mut known: std::collections::HashMap<String, &'static str> = std::collections::HashMap::new();
    known.insert(value.to_string(), kind_static(kind));
    let mut items = vec![];
    for line in out.lines() {
        let Some(start) = line.find("{\"generated\"") else { continue };
        let Some(end) = line.rfind('}') else { bad += 1; continue };
        if end < start {
            bad += 1;
            continue;
        }
        match serde_json::from_str::<serde_json::Value>(&line[start..=end]) {
            Ok(v) => {
                read += 1;
                items.push(v)
            }
            Err(_) => bad += 1,
        }
    }
    for v in &items {
        if let (Some(t), Some(d)) = (v["type"].as_str(), v["data"].as_str()) {
            if let Some((nk, _, _)) = sf_map(t) {
                known.entry(d.trim().to_string()).or_insert(nk);
            }
        }
    }
    for v in &items {
        let (t, data, src) = (v["type"].as_str().unwrap_or(""), v["data"].as_str().unwrap_or("").trim(), v["source"].as_str().unwrap_or(""));
        let Some((nk, lk, label)) = sf_map(t) else {
            skipped += 1;
            continue;
        };
        if data.is_empty() || data == src {
            continue;
        }
        let data = if nk == "ASN" && !data.to_uppercase().starts_with("AS") { format!("AS{data}") } else { data.to_string() };
        let sk = *known.get(src).unwrap_or(&sf_guess(src));
        let s = b.ent(sk, src);
        let d = b.ent(nk, &data);
        b.link(&s, &d, lk, label);
        if let Some(when) = v["generated"].as_i64().and_then(|g| chrono::DateTime::from_timestamp(g, 0)) {
            if let Some(l) = b.links.iter_mut().find(|l| l.src == s && l.dst == d && l.label == label) {
                l.datetime_utc = when.format("%Y-%m-%d %H:%M:%S").to_string();
            }
        }
        if let Some(m) = v["module"].as_str() {
            b.attr(&d, "spiderfoot_module", m);
        }
    }
    b.notes.push(format!("{read} SpiderFoot records read, {bad} unreadable, {skipped} of types not mapped"));
}

fn kind_static(k: &str) -> &'static str {
    crate::adapters::KINDS.iter().find(|x| **x == k).copied().unwrap_or("Other")
}
pub const KINDS: &[&str] = &[
    "Domain", "Host", "IP", "Netblock", "ASN", "URL", "Email", "Username", "Account", "Person",
    "Organisation", "Phone", "Wallet", "Hash", "Location", "Document", "Other",
];

#[cfg(test)]
mod tests {
    use super::*;

    fn has(b: &Batch, kind: &str, value: &str) -> bool {
        b.entities.iter().any(|e| e.kind == kind && e.value == value)
    }
    fn linked(b: &Batch, label: &str, value: &str) -> bool {
        b.links.iter().any(|l| l.label == label && l.dst.ends_with(&format!("|{value}")))
    }

    #[test]
    fn dig_real_output() {
        let mut b = Batch::new("dig", "");
        parse_dig(&mut b, "Domain", "example.org", include_str!("../tests/fixtures/dig_example.txt"));
        assert!(linked(&b, "resolves to", "172.66.157.237"));
        assert!(linked(&b, "resolves to", "2606:4700:10::ac42:9ded"));
        assert!(linked(&b, "NS record", "mitch.ns.cloudflare.com"));
        assert!(!b.entities.iter().any(|e| e.value.is_empty() || e.value == "."), "null MX skipped");
        assert!(b.entities[0].attrs["txt"].contains("v=spf1 -all"));
        assert!(!has(&b, "Host", "1.1.1.1#53"));
    }

    #[test]
    fn whois_real_output() {
        let mut b = Batch::new("whois", "");
        parse_whois(&mut b, "Domain", "example.org", include_str!("../tests/fixtures/whois_example.txt"));
        let d = &b.entities[0];
        assert_eq!(d.attrs["registrar"], "ICANN");
        assert!(d.attrs["created"].starts_with("1995-08-31"));
        assert!(linked(&b, "registered with", "ICANN"));
        assert!(linked(&b, "NS record", "katelyn.ns.cloudflare.com"));
        let mut ip = Batch::new("whois", "");
        parse_whois(&mut ip, "IP", "93.184.215.14", include_str!("../tests/fixtures/whois_ip.txt"));
        assert!(ip.entities[0].attrs.contains_key("netname"));
        let mut arin = Batch::new("whois", "");
        parse_whois(&mut arin, "IP", "172.66.157.237", "OrgName: Cloudflare, Inc.\nOrganization: Cloudflare, Inc. (CLOUD14)\n");
        assert_eq!(arin.entities.iter().filter(|e| e.kind == "Organisation").count(), 1);
    }

    #[test]
    fn sherlock_maigret_holehe_files() {
        let mut b = Batch::new("sherlock", "");
        parse_sherlock(&mut b, "alice", include_str!("../tests/fixtures/sherlock_alice.csv")).unwrap();
        assert!(has(&b, "Account", "https://www.github.com/alice") && has(&b, "Account", "https://keybase.io/alice"));
        assert!(!has(&b, "Account", "https://www.reddit.com/user/alice"), "Available is not Claimed");

        let mut m = Batch::new("maigret", "");
        parse_maigret(&mut m, "alice", include_str!("../tests/fixtures/report_alice_simple.json")).unwrap();
        let gh = m.entities.iter().find(|e| e.value == "https://github.com/alice").unwrap();
        assert_eq!(gh.attrs["fullname"], "Alice Example");
        assert_eq!(m.entities.len(), 3);

        let mut h = Batch::new("holehe", "");
        parse_holehe(&mut h, "alice@example.org", include_str!("../tests/fixtures/holehe_1798000000_alice@example.org_results.csv")).unwrap();
        assert!(has(&h, "Account", "github.com: alice@example.org"));
        let sp = h.entities.iter().find(|e| e.value.starts_with("spotify.com")).unwrap();
        assert_eq!(sp.attrs["email_recovery"], "a***@e*****.org");
        assert!(!h.entities.iter().any(|e| e.value.starts_with("twitter.com")));
    }

    #[test]
    fn spiderfoot_records_with_junk() {
        let mut b = Batch::new("spiderfoot", "");
        parse_spiderfoot(&mut b, "Domain", "example.org", include_str!("../tests/fixtures/spiderfoot_example.json"));
        assert!(linked(&b, "related host", "www.example.org"));
        assert!(linked(&b, "resolves to", "192.0.2.10"));
        assert!(linked(&b, "in ASN", "AS13335"));
        assert!(linked(&b, "email found", "info@example.org"));
        assert!(has(&b, "URL", "https://x.example/?q=\"}{\""), "quotes and braces inside data");
        assert!(b.notes[0].contains("6 SpiderFoot records read") && b.notes[0].contains("1 of types not mapped"));
        let src = &b.links.iter().find(|l| l.label == "resolves to").unwrap().src;
        assert_eq!(src, "Host|www.example.org");
    }

    #[test]
    fn plan_rejects_option_injection() {
        assert!(plan("whois", "Domain", "-h evil").is_err() || which("whois").is_none());
    }
}
