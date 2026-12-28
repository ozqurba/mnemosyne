// Writes public/third-party-licenses.txt: every library and data set that ships inside
// Mnemosyne, with its licence and the licence text the package carries. Runs before each build
// (npm run build), so the file always matches the code it is built with.
//
// Rust: crates reachable from the app (dev-only crates left out), from `cargo metadata`.
// Web: the packages in "dependencies", the Svelte runtime, and what they need, from node_modules.
// Identical licence texts are printed once and named after that.
import { execFileSync } from "node:child_process";
import { createHash } from "node:crypto";
import { existsSync, mkdirSync, readdirSync, readFileSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const here = dirname(dirname(fileURLToPath(import.meta.url)));
const out = join(here, "public", "third-party-licenses.txt");
const LICENSE_FILE = /^(licen[cs]e|copying|notice|unlicense)([-._].*)?$/i;

function licenceTexts(dir) {
  let names = [];
  try { names = readdirSync(dir); } catch { return []; }
  return names
    .filter((n) => LICENSE_FILE.test(n))
    .sort()
    .map((n) => ({ name: n, text: readFileSync(join(dir, n), "utf8").replace(/\r\n/g, "\n").trim() }))
    .filter((f) => f.text);
}

// ---- Rust ----
function rustPackages() {
  const meta = JSON.parse(
    execFileSync("cargo", ["metadata", "--format-version", "1", "--locked", "--manifest-path", join(here, "src-tauri", "Cargo.toml")], {
      encoding: "utf8", maxBuffer: 256 << 20, stdio: ["ignore", "pipe", "inherit"],
    }),
  );
  const byId = new Map(meta.packages.map((p) => [p.id, p]));
  const nodes = new Map(meta.resolve.nodes.map((n) => [n.id, n]));
  const seen = new Set();
  const todo = [meta.resolve.root];
  while (todo.length) {
    const id = todo.pop();
    if (seen.has(id)) continue;
    seen.add(id);
    for (const d of nodes.get(id)?.deps ?? []) {
      if (d.dep_kinds.some((k) => k.kind !== "dev")) todo.push(d.pkg);
    }
  }
  seen.delete(meta.resolve.root);
  return [...seen].map((id) => {
    const p = byId.get(id);
    return { name: p.name, version: p.version, license: p.license ?? (p.license_file ? "see file" : "not stated"), url: p.repository ?? "", files: licenceTexts(dirname(p.manifest_path)) };
  });
}

// ---- Web ----
function webPackages() {
  const root = JSON.parse(readFileSync(join(here, "package.json"), "utf8"));
  const start = [...Object.keys(root.dependencies ?? {}), "svelte"]; // Svelte's runtime is compiled into the page
  const found = new Map();
  const find = (name, from) => {
    for (let d = from; ; d = dirname(d)) {
      const c = join(d, "node_modules", name);
      if (existsSync(join(c, "package.json"))) return c;
      if (d === dirname(d) || d === here) break;
    }
    const c = join(here, "node_modules", name);
    return existsSync(join(c, "package.json")) ? c : null;
  };
  const todo = start.map((n) => [n, here]);
  while (todo.length) {
    const [name, from] = todo.pop();
    const dir = find(name, from);
    if (!dir || found.has(dir)) continue;
    const pj = JSON.parse(readFileSync(join(dir, "package.json"), "utf8"));
    const lic = typeof pj.license === "string" ? pj.license : pj.license?.type ?? (pj.licenses ?? []).map((l) => l.type).join(" OR ") ?? "";
    const url = typeof pj.repository === "string" ? pj.repository : pj.repository?.url ?? pj.homepage ?? "";
    found.set(dir, { name: pj.name, version: pj.version, license: lic || "not stated", url: url.replace(/^git\+/, ""), files: licenceTexts(dir) });
    for (const dep of Object.keys(pj.dependencies ?? {})) todo.push([dep, dir]);
  }
  return [...found.values()];
}

// ---- Data sets that come with the app ----
const DATA = [
  { name: "GeoNames place names (src/data)", license: "CC BY 4.0", url: "https://www.geonames.org", text: "Place names: GeoNames, https://www.geonames.org, licensed under Creative Commons Attribution 4.0 (https://creativecommons.org/licenses/by/4.0/). Trimmed and rebuilt for Mnemosyne." },
  { name: "Natural Earth (country borders, through world-atlas)", license: "Public domain", url: "https://www.naturalearthdata.com", text: "Made with Natural Earth. Free vector and raster map data @ naturalearthdata.com." },
];

function render(sections) {
  const seen = new Map();
  const lines = [
    "Mnemosyne: third-party software and data",
    "",
    "Mnemosyne itself is MIT licensed (see LICENSE). It is built with the libraries and data below;",
    "each is used under its own licence, given with it. Tools that Mnemosyne runs (Sherlock, nmap,",
    "SpiderFoot…) are not part of it: you install them yourself, under their own licences.",
    "",
  ];
  for (const [title, list] of sections) {
    lines.push("=".repeat(78), title, "=".repeat(78), "");
    for (const p of list.sort((a, b) => a.name.localeCompare(b.name) || String(a.version).localeCompare(String(b.version)))) {
      lines.push(`${p.name}${p.version ? " " + p.version : ""}`, `  Licence: ${p.license}`);
      if (p.url) lines.push(`  Source:  ${p.url}`);
      const files = p.files ?? (p.text ? [{ name: "notice", text: p.text }] : []);
      if (!files.length) lines.push("  (the package carries no licence file; the licence named above applies)");
      for (const f of files) {
        const h = createHash("sha256").update(f.text).digest("hex");
        const first = seen.get(h);
        if (first) {
          lines.push(`  ${f.name}: same text as ${first}`);
        } else {
          seen.set(h, `${p.name} ${p.version ?? ""} ${f.name}`.replace(/\s+/g, " "));
          lines.push(`  ${f.name}:`, "", ...f.text.split("\n").map((l) => (l ? "    " + l : "")), "");
        }
      }
      lines.push("");
    }
  }
  return lines.join("\n");
}

const rust = rustPackages();
const web = webPackages();
mkdirSync(dirname(out), { recursive: true });
writeFileSync(out, render([["Rust libraries (the app)", rust], ["Web libraries (the window)", web], ["Data", DATA]]));
console.log(`third-party-licenses.txt: ${rust.length} Rust crates, ${web.length} web packages`);
