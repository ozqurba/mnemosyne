//! The one door into the graph for anything a tool or the terminal found.
//!
//! A tool adapter or the text extractor fills a `Batch` (candidate nodes and links).
//! The user sees it in the import preview, unticks what is wrong, and only then
//! `Case::import_batch` writes it, with the tool and command recorded as the source.

use regex::Regex;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::sync::OnceLock;

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct CandEntity {
    /// Stable id inside the batch: type + value.
    pub key: String,
    #[serde(rename = "type")]
    pub kind: String,
    pub value: String,
    #[serde(default)]
    pub label: String,
    #[serde(default)]
    pub attrs: BTreeMap<String, String>,
    /// Set when this type + value is already on the graph.
    #[serde(default)]
    pub existing_id: Option<i64>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct CandLink {
    pub src: String,
    pub dst: String,
    #[serde(rename = "type")]
    pub kind: String,
    #[serde(default)]
    pub label: String,
    #[serde(default)]
    pub datetime_utc: String,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
pub struct Batch {
    /// Which tool produced it: "terminal", "dig", "sherlock", …
    pub tool: String,
    /// The command line or other context, stored with every source row.
    pub detail: String,
    pub entities: Vec<CandEntity>,
    pub links: Vec<CandLink>,
    /// Lines worth showing the user (counts, warnings).
    #[serde(default)]
    pub notes: Vec<String>,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
pub struct ImportResult {
    pub added: usize,
    pub updated: usize,
    pub links: usize,
}

pub fn key(kind: &str, value: &str) -> String {
    format!("{kind}|{value}")
}

impl Batch {
    pub fn new(tool: &str, detail: &str) -> Self {
        Batch { tool: tool.into(), detail: detail.into(), ..Default::default() }
    }

    /// Add a node (once) and return its key.
    pub fn ent(&mut self, kind: &str, value: &str) -> String {
        let value = value.trim().trim_end_matches('.').to_string();
        let k = key(kind, &value);
        if !self.entities.iter().any(|e| e.key == k) {
            self.entities.push(CandEntity {
                key: k.clone(),
                kind: kind.into(),
                value,
                label: String::new(),
                attrs: BTreeMap::new(),
                existing_id: None,
            });
        }
        k
    }

    pub fn label(&mut self, k: &str, label: &str) {
        if let Some(e) = self.entities.iter_mut().find(|e| e.key == k) {
            e.label = label.to_string();
        }
    }

    pub fn attr(&mut self, k: &str, name: &str, value: &str) {
        let value = value.trim();
        if value.is_empty() {
            return;
        }
        if let Some(e) = self.entities.iter_mut().find(|e| e.key == k) {
            e.attrs
                .entry(name.to_string())
                .and_modify(|v| {
                    if !v.split("; ").any(|x| x == value) {
                        v.push_str("; ");
                        v.push_str(value);
                    }
                })
                .or_insert_with(|| value.to_string());
        }
    }

    pub fn link(&mut self, src: &str, dst: &str, kind: &str, label: &str) {
        if src == dst {
            return;
        }
        let exists = self
            .links
            .iter()
            .any(|l| l.src == src && l.dst == dst && l.label == label);
        if !exists {
            self.links.push(CandLink {
                src: src.into(),
                dst: dst.into(),
                kind: kind.into(),
                label: label.into(),
                datetime_utc: String::new(),
            });
        }
    }
}

// ---------------------------------------------------------------------------
// Text extraction (terminal selection, pasted output, any tool without an adapter)
// ---------------------------------------------------------------------------

fn re(cell: &'static OnceLock<Regex>, pat: &str) -> &'static Regex {
    cell.get_or_init(|| Regex::new(pat).expect("valid regex"))
}

/// Undo common defanging: hxxp, [.], (.), [:], [@].
pub fn refang(s: &str) -> String {
    s.replace("hxxps", "https")
        .replace("hxxp", "http")
        .replace("[.]", ".")
        .replace("(.)", ".")
        .replace("[:]", ":")
        .replace("[@]", "@")
        .replace("[at]", "@")
}

/// File endings that look like a TLD but are not (main.rs, notes.txt, …).
const NOT_TLD: &[&str] = &[
    "txt", "py", "rs", "js", "ts", "json", "csv", "png", "jpg", "jpeg", "gif", "html", "htm", "md",
    "sh", "log", "conf", "lua", "svelte", "toml", "lock", "zip", "gz", "tar", "exe", "dll", "so",
    "yml", "yaml", "xml", "pdf", "doc", "docx", "xlsx", "db", "sqlite", "star", "tmp", "bak", "cfg",
    "ini", "service", "desktop", "pyc", "whl", "deb", "rpm", "iso", "img", "mp4", "mp3", "webp",
];

/// Find nodes in free text: URLs, emails, IPs, netblocks, ASNs, domains, hashes, wallets.
pub fn extract_text(text: &str, tool: &str, detail: &str) -> Batch {
    static URL: OnceLock<Regex> = OnceLock::new();
    static EMAIL: OnceLock<Regex> = OnceLock::new();
    static CIDR: OnceLock<Regex> = OnceLock::new();
    static IPV4: OnceLock<Regex> = OnceLock::new();
    static IPV6: OnceLock<Regex> = OnceLock::new();
    static ASN: OnceLock<Regex> = OnceLock::new();
    static DOMAIN: OnceLock<Regex> = OnceLock::new();
    static HASH: OnceLock<Regex> = OnceLock::new();
    static ETH: OnceLock<Regex> = OnceLock::new();
    static BTC: OnceLock<Regex> = OnceLock::new();

    let text = refang(text);
    let mut b = Batch::new(tool, detail);
    let mut used: Vec<(usize, usize)> = vec![]; // spans already claimed by a longer match
    let free = |used: &Vec<(usize, usize)>, s: usize, e: usize| !used.iter().any(|&(a, z)| s < z && e > a);

    for m in re(&URL, r#"https?://[^\s"'<>()\[\]{}|\\^`]+"#).find_iter(&text) {
        let v = m.as_str().trim_end_matches(['.', ',', ';', ':', '!', '?']);
        b.ent("URL", v);
        used.push((m.start(), m.end()));
    }
    for m in re(&EMAIL, r"[A-Za-z0-9._%+-]+@[A-Za-z0-9.-]+\.[A-Za-z]{2,}").find_iter(&text) {
        if free(&used, m.start(), m.end()) {
            b.ent("Email", &m.as_str().to_lowercase());
            used.push((m.start(), m.end()));
        }
    }
    // "a.b.c.d - e.f.g.h" (whois NetRange / inetnum) are range ends, not hosts.
    static RANGE: OnceLock<Regex> = OnceLock::new();
    for m in re(&RANGE, r"\b(?:\d{1,3}\.){3}\d{1,3}\s*-\s*(?:\d{1,3}\.){3}\d{1,3}\b").find_iter(&text) {
        used.push((m.start(), m.end()));
    }
    for m in re(&CIDR, r"\b(?:\d{1,3}\.){3}\d{1,3}/\d{1,2}\b").find_iter(&text) {
        if free(&used, m.start(), m.end()) && valid_ipv4(m.as_str().split('/').next().unwrap_or("")) {
            b.ent("Netblock", m.as_str());
            used.push((m.start(), m.end()));
        }
    }
    for m in re(&IPV4, r"\b(?:\d{1,3}\.){3}\d{1,3}\b").find_iter(&text) {
        if free(&used, m.start(), m.end()) && valid_ipv4(m.as_str()) {
            b.ent("IP", m.as_str());
            used.push((m.start(), m.end()));
        }
    }
    for m in re(&IPV6, r"\b(?:[0-9a-fA-F]{1,4}:){2,7}[0-9a-fA-F]{0,4}(?:::[0-9a-fA-F]{1,4})?\b").find_iter(&text) {
        let v = m.as_str();
        if free(&used, m.start(), m.end()) && v.matches(':').count() >= 2 && v.chars().any(|c| c.is_ascii_hexdigit()) && !v.chars().all(|c| c.is_ascii_digit() || c == ':') {
            b.ent("IP", &v.to_lowercase());
            used.push((m.start(), m.end()));
        }
    }
    for m in re(&ASN, r"\bAS\d{1,10}\b").find_iter(&text) {
        b.ent("ASN", m.as_str());
        used.push((m.start(), m.end()));
    }
    for m in re(&HASH, r"\b(?:[0-9a-fA-F]{64}|[0-9a-fA-F]{40}|[0-9a-fA-F]{32})\b").find_iter(&text) {
        if free(&used, m.start(), m.end()) {
            b.ent("Hash", &m.as_str().to_lowercase());
            used.push((m.start(), m.end()));
        }
    }
    for m in re(&ETH, r"\b0x[0-9a-fA-F]{40}\b").find_iter(&text) {
        if free(&used, m.start(), m.end()) {
            b.ent("Wallet", m.as_str());
            used.push((m.start(), m.end()));
        }
    }
    for m in re(&BTC, r"\b(?:bc1[ac-hj-np-z02-9]{25,62}|[13][a-km-zA-HJ-NP-Z1-9]{25,34})\b").find_iter(&text) {
        if free(&used, m.start(), m.end()) {
            b.ent("Wallet", m.as_str());
            used.push((m.start(), m.end()));
        }
    }
    for m in re(&DOMAIN, r"\b(?:[A-Za-z0-9](?:[A-Za-z0-9-]{0,61}[A-Za-z0-9])?\.)+[A-Za-z]{2,24}\b").find_iter(&text) {
        if !free(&used, m.start(), m.end()) {
            continue;
        }
        let v = m.as_str().to_lowercase();
        let tld = v.rsplit('.').next().unwrap_or("");
        if NOT_TLD.contains(&tld) {
            continue;
        }
        b.ent(domain_or_host(&v), &v);
        used.push((m.start(), m.end()));
    }
    b
}

/// Second-level suffixes under which a name is still a registrable domain
/// (example.com.tr, example.co.uk). Not the whole public suffix list: the common ones.
const TWO_PART: &[&str] = &[
    "com.tr", "org.tr", "net.tr", "gov.tr", "edu.tr", "k12.tr", "bel.tr", "av.tr", "gen.tr", "biz.tr", "info.tr", "web.tr", "tsk.tr", "pol.tr",
    "co.uk", "org.uk", "ac.uk", "gov.uk", "me.uk", "ltd.uk", "plc.uk", "net.uk",
    "com.au", "net.au", "org.au", "edu.au", "gov.au", "co.nz", "org.nz", "govt.nz",
    "co.jp", "ne.jp", "or.jp", "ac.jp", "go.jp", "co.kr", "or.kr", "com.cn", "net.cn", "org.cn", "gov.cn",
    "com.br", "net.br", "org.br", "gov.br", "com.ar", "com.mx", "com.co", "com.pe", "com.ve",
    "co.in", "net.in", "org.in", "gov.in", "ac.in", "co.za", "org.za", "gov.za", "ac.za",
    "com.sg", "com.my", "com.hk", "com.tw", "co.id", "co.il", "org.il", "ac.il", "co.th",
    "com.ua", "org.ua", "gov.ua", "com.ru", "org.ru", "com.pl", "com.eg", "com.sa", "com.pk", "com.ng",
    "gov.ir", "ac.ir", "co.ir", "com.az", "com.cy", "ac.cy", "gov.cy",
];

/// "Domain" for a registrable name (example.org, example.com.tr), "Host" for a name under one.
pub fn domain_or_host(name: &str) -> &'static str {
    let n = name.trim().trim_end_matches('.').to_lowercase();
    let labels = n.split('.').count();
    let two = n.rsplitn(3, '.').take(2).collect::<Vec<_>>();
    let suffix_two = if two.len() == 2 { format!("{}.{}", two[1], two[0]) } else { String::new() };
    let base = if TWO_PART.contains(&suffix_two.as_str()) { 3 } else { 2 };
    if labels > base { "Host" } else { "Domain" }
}

pub fn valid_ipv4(s: &str) -> bool {
    let parts: Vec<&str> = s.split('.').collect();
    parts.len() == 4 && parts.iter().all(|p| !p.is_empty() && p.len() <= 3 && p.parse::<u16>().map(|n| n <= 255).unwrap_or(false))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kinds(b: &Batch) -> Vec<(String, String)> {
        let mut v: Vec<_> = b.entities.iter().map(|e| (e.kind.clone(), e.value.clone())).collect();
        v.sort();
        v
    }

    #[test]
    fn extracts_common_indicators() {
        let t = "Contact admin@Example.org or see hxxps://evil[.]example.com/login?x=1.\n\
                 A record 192.0.2.10, net 198.51.100.0/24, AS13335, not 999.1.1.1.\n\
                 NetRange: 172.64.0.0 - 172.71.255.255\n\
                 mx.mail.example.net, file notes.txt, sha256 \
                 e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855 \
                 wallet 0x52908400098527886E0F7030069857D2E4169EE7";
        let b = extract_text(t, "terminal", "");
        let k = kinds(&b);
        assert!(k.contains(&("Email".into(), "admin@example.org".into())));
        assert!(k.contains(&("URL".into(), "https://evil.example.com/login?x=1".into())));
        assert!(k.contains(&("IP".into(), "192.0.2.10".into())));
        assert!(k.contains(&("Netblock".into(), "198.51.100.0/24".into())));
        assert!(k.contains(&("ASN".into(), "AS13335".into())));
        assert!(k.contains(&("Host".into(), "mx.mail.example.net".into())));
        assert!(k.iter().any(|(t, _)| t == "Hash"));
        assert!(k.iter().any(|(t, _)| t == "Wallet"));
        // not a domain, not an IP, and the domain inside the email/URL is not repeated
        assert!(!k.iter().any(|(_, v)| v == "notes.txt" || v == "999.1.1.1" || v == "172.64.0.0" || v == "example.org"));
        assert!(!k.iter().any(|(_, v)| v == "evil.example.com"));
    }

    #[test]
    fn domain_or_host_knows_two_part_suffixes() {
        assert_eq!(domain_or_host("pardus.org.tr"), "Domain");
        assert_eq!(domain_or_host("www.pardus.org.tr"), "Host");
        assert_eq!(domain_or_host("example.co.uk."), "Domain");
        assert_eq!(domain_or_host("example.org"), "Domain");
        assert_eq!(domain_or_host("mail.example.org"), "Host");
        assert_eq!(domain_or_host("org.tr"), "Domain");
    }

    #[test]
    fn batch_dedupes_and_merges_attrs() {
        let mut b = Batch::new("t", "");
        let a = b.ent("Domain", "example.org.");
        let a2 = b.ent("Domain", "example.org");
        assert_eq!(a, a2);
        b.attr(&a, "ns", "ns1");
        b.attr(&a, "ns", "ns2");
        b.attr(&a, "ns", "ns1");
        assert_eq!(b.entities[0].attrs["ns"], "ns1; ns2");
        let ip = b.ent("IP", "192.0.2.1");
        b.link(&a, &ip, "Network", "resolves to");
        b.link(&a, &ip, "Network", "resolves to");
        assert_eq!(b.links.len(), 1);
    }
}
