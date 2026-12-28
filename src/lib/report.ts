// Case report (M19): one plain HTML page from the board. Pure functions, so they are tested
// without the app. The page loads nothing from the web: no scripts, no fonts, no remote images,
// and web addresses are written as text (open them in your own browser).

import type { Card, Entity, Graph, Link, Source } from "./api";
import { timeline } from "./timeline.ts";

/** Types left out by "Leave out people" (same list as api.ts and the Rust side). */
const PEOPLE = ["Person", "Email", "Username", "Account", "Phone"];

export type ReportOpts = {
  /** "all": the whole case; "selected": the selected nodes (and, with `neighbours`, what they link to). */
  scope: "all" | "selected";
  neighbours: boolean;
  people: boolean;
  graph: boolean;
  evidence: boolean;
  timeline: boolean;
  sources: boolean;
};

export const DEFAULT_OPTS: ReportOpts = { scope: "all", neighbours: true, people: true, graph: true, evidence: true, timeline: true, sources: true };

/** The node ids the report is about. */
export function pickNodes(g: Graph, selected: number[], o: ReportOpts): Set<number> {
  let ids = new Set(o.scope === "all" || !selected.length ? g.entities.map((e) => e.id) : selected);
  if (o.scope === "selected" && o.neighbours) {
    const more = new Set(ids);
    for (const l of g.links) {
      if (ids.has(l.src)) more.add(l.dst);
      if (ids.has(l.dst)) more.add(l.src);
    }
    ids = more;
  }
  if (!o.people) for (const e of g.entities) if (PEOPLE.includes(e.type)) ids.delete(e.id);
  return ids;
}

/** The part of the board in the report: those nodes, links between them, evidence pinned to them. */
export function subGraph(g: Graph, ids: Set<number>, all: boolean): Graph {
  return {
    entities: g.entities.filter((e) => ids.has(e.id)),
    links: g.links.filter((l) => ids.has(l.src) && ids.has(l.dst)),
    // Loose notes and photos belong to the case as a whole: only in a whole-case report.
    cards: g.cards.filter((c) => c.entities.some((id) => ids.has(id)) || (all && !c.entities.length)),
  };
}

const ESC: Record<string, string> = { "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" };
export const esc = (s: unknown) => String(s ?? "").replace(/[&<>"']/g, (c) => ESC[c]);
const when = (utc: string) => esc((utc || "").replace("T", " ").replace(/Z$/, " UTC"));
const base = (p: string) => p.split(/[\\/]/).pop() ?? "";

export type ReportInput = {
  title: string;
  question: string;
  summary: string;
  g: Graph;
  sources: Source[];
  selected: number[];
  opts: ReportOpts;
  /** "2026-12-28T14:30:00Z" */
  generated: string;
  version: string;
  /** File name of the graph picture next to the report, or "" for none. */
  graphFile: string;
};

/** The page, and the photo cards whose files go into evidence/. */
export function buildReport(r: ReportInput): { html: string; cards: number[] } {
  const all = r.opts.scope === "all" || !r.selected.length;
  const ids = pickNodes(r.g, r.selected, r.opts);
  const g = subGraph(r.g, ids, all);
  const byId = new Map(g.entities.map((e) => [e.id, e]));
  const name = (id: number) => { const e = byId.get(id); return e ? e.label || e.value : `#${id}`; };
  const srcOf = (k: "entity_id" | "link_id", id: number) => r.sources.filter((s) => s[k] === id);
  const linkIds = new Set(g.links.map((l) => l.id));
  const usedSources = r.sources.filter((s) => (s.entity_id !== null && ids.has(s.entity_id)) || (s.link_id !== null && linkIds.has(s.link_id)));

  const parts: string[] = [];
  const h = (s: string) => parts.push(s);

  // ---- head ----
  h(`<header><h1>${esc(r.title)}</h1>`);
  if (r.question.trim()) h(`<p class="q"><strong>Question:</strong> ${esc(r.question)}</p>`);
  const scope = all ? "the whole case" : `${r.selected.length} selected node${r.selected.length === 1 ? "" : "s"}${r.opts.neighbours ? " and what they link to" : ""}`;
  h(`<p class="meta">Report on ${esc(scope)}${r.opts.people ? "" : ", people left out"} · ${g.entities.length} nodes · ${g.links.length} links · ${g.cards.length} photos and notes<br>Made ${when(r.generated)} with Mnemosyne ${esc(r.version)}. All times are UTC.</p></header>`);

  // ---- summary ----
  if (r.summary.trim()) h(`<section><h2>Findings</h2>${r.summary.trim().split(/\n\s*\n/).map((p) => `<p>${esc(p).replace(/\n/g, "<br>")}</p>`).join("")}</section>`);

  // ---- graph ----
  if (r.opts.graph && r.graphFile) h(`<section><h2>Graph</h2><img class="graph" src="${esc(r.graphFile)}" alt="The link graph"></section>`);

  // ---- nodes ----
  const types = [...new Set(g.entities.map((e) => e.type))].sort();
  h(`<section><h2>Nodes</h2>`);
  for (const t of types) {
    h(`<h3>${esc(t)}</h3><table><thead><tr><th>Value</th><th>Details</th>${r.opts.sources ? "<th>Where it came from</th>" : ""}</tr></thead><tbody>`);
    for (const e of g.entities.filter((x) => x.type === t).sort((a, b) => a.value.localeCompare(b.value))) h(nodeRow(e, r.opts.sources ? srcOf("entity_id", e.id) : null));
    h(`</tbody></table>`);
  }
  if (!g.entities.length) h(`<p class="muted">No nodes.</p>`);
  h(`</section>`);

  // ---- links ----
  if (g.links.length) {
    h(`<section><h2>Links</h2><table><thead><tr><th>From</th><th>Link</th><th>To</th><th>Date</th>${r.opts.sources ? "<th>Where it came from</th>" : ""}</tr></thead><tbody>`);
    for (const l of g.links) h(linkRow(l, name, r.opts.sources ? srcOf("link_id", l.id) : null));
    h(`</tbody></table></section>`);
  }

  // ---- evidence ----
  const cards: number[] = [];
  if (r.opts.evidence && g.cards.length) {
    h(`<section><h2>Evidence</h2>`);
    for (const c of g.cards) {
      if (c.kind === "photo") cards.push(c.id);
      h(cardBlock(c, c.entities.filter((id) => byId.has(id)).map(name)));
    }
    h(`</section>`);
  }

  // ---- timeline ----
  if (r.opts.timeline) {
    const ev = timeline(g, { added: false });
    if (ev.length) {
      h(`<section><h2>Timeline</h2><table class="tl"><tbody>`);
      for (const e of ev) h(`<tr><td class="mono nowrap">${esc(e.when.replace("T", " "))}</td><td>${esc(e.text)}</td></tr>`);
      h(`</tbody></table></section>`);
    }
  }

  // ---- method ----
  const tools = new Map<string, number>();
  for (const s of usedSources) tools.set(s.tool, (tools.get(s.tool) ?? 0) + 1);
  h(`<section><h2>How this was found</h2>`);
  if (tools.size) h(`<p>${[...tools].sort((a, b) => b[1] - a[1]).map(([t, n]) => `<strong>${esc(t)}</strong> (${n})`).join(", ")}. "manual" is what was typed in by hand; "browser" was read from a page with the browser extension.</p>`);
  h(`<p class="muted">Photos are copies in <span class="mono">evidence/</span>; each was checked against its SHA-256 when this report was made. The originals stay in the case's <span class="mono">shots/</span> folder and are listed in <span class="mono">MANIFEST.csv</span>. Web addresses in this report are text, not links: open them yourself, in the browser you use for this work.</p></section>`);

  const html = `<!doctype html>
<html lang="en"><head><meta charset="utf-8">
<meta http-equiv="Content-Security-Policy" content="default-src 'none'; img-src 'self' data:; style-src 'unsafe-inline'">
<meta name="referrer" content="no-referrer">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>${esc(r.title)} · report</title>
<style>${CSS}</style></head>
<body>
${parts.join("\n")}
</body></html>
`;
  return { html, cards };

  function nodeRow(e: Entity, src: Source[] | null) {
    const fields = Object.entries(e.attrs ?? {}).filter(([, v]) => String(v).trim());
    const details = [
      e.label && e.label !== e.value ? `<div><em>${esc(e.label)}</em></div>` : "",
      e.confidence ? `<div>Confidence: ${esc(e.confidence)}</div>` : "",
      fields.length ? `<dl>${fields.map(([k, v]) => `<dt>${esc(k)}</dt><dd>${esc(v)}</dd>`).join("")}</dl>` : "",
      e.notes.trim() ? `<div class="notes">${esc(e.notes).replace(/\n/g, "<br>")}</div>` : "",
    ].join("");
    return `<tr><td class="v">${esc(e.value)}</td><td>${details || '<span class="muted">–</span>'}</td>${src ? `<td>${sourceList(src)}</td>` : ""}</tr>`;
  }

  function linkRow(l: Link, nm: (id: number) => string, src: Source[] | null) {
    const what = [l.label || l.type, l.confidence ? `(${l.confidence})` : ""].filter(Boolean).join(" ");
    return `<tr><td class="v">${esc(nm(l.src))}</td><td>${esc(what)}</td><td class="v">${esc(nm(l.dst))}</td><td class="mono nowrap">${when(l.datetime_utc) || "–"}</td>${src ? `<td>${sourceList(src)}</td>` : ""}</tr>`;
  }

  function sourceList(src: Source[]) {
    if (!src.length) return `<span class="muted">–</span>`;
    return `<ul class="src">${src.map((s) => `<li><strong>${esc(s.tool)}</strong> <span class="muted">${when(s.created_utc)}</span>${s.detail ? `<div class="mono small">${esc(s.detail)}</div>` : ""}</li>`).join("")}</ul>`;
  }

  function cardBlock(c: Card, pinned: string[]) {
    const head = `<div class="cap">${c.kind === "photo" ? "Photo" : "Note"} · ${when(c.captured_utc)}${pinned.length ? ` · on ${pinned.map(esc).join(", ")}` : ""}</div>`;
    if (c.kind === "note") return `<figure class="card">${head}<div class="notes">${esc(c.text).replace(/\n/g, "<br>")}</div></figure>`;
    const file = `evidence/${base(c.path)}`;
    return `<figure class="card">${head}<img src="${esc(file)}" alt="">${c.text.trim() ? `<figcaption>${esc(c.text).replace(/\n/g, "<br>")}</figcaption>` : ""}<dl>${c.source_url ? `<dt>From</dt><dd class="mono">${esc(c.source_url)}</dd>` : ""}<dt>File</dt><dd class="mono">${esc(file)}</dd><dt>SHA-256</dt><dd class="mono">${esc(c.sha256)}</dd></dl></figure>`;
  }
}

const CSS = `
body { font: 14px/1.5 system-ui, sans-serif; color: #000; background: #fff; max-width: 1000px; margin: 24px auto; padding: 0 20px; }
h1 { font-size: 24px; margin: 0 0 6px; } h2 { font-size: 18px; border-bottom: 1px solid #000; padding-bottom: 2px; margin-top: 28px; }
h3 { font-size: 14px; margin: 16px 0 4px; }
.q { font-size: 15px; } .meta, .muted { color: #555; } .meta { font-size: 12px; }
table { width: 100%; border-collapse: collapse; margin: 4px 0 8px; table-layout: fixed; } td { overflow-wrap: anywhere; } th, td { border: 1px solid #bbb; padding: 4px 6px; text-align: left; vertical-align: top; }
th { background: #f2f2f2; font-weight: 600; } td.v { overflow-wrap: anywhere; font-weight: 600; width: 30%; }
dl { margin: 0; display: grid; grid-template-columns: max-content 1fr; gap: 0 8px; } dt { color: #555; } dd { margin: 0; overflow-wrap: anywhere; }
.mono { font-family: ui-monospace, monospace; font-size: 12px; overflow-wrap: anywhere; } .small { font-size: 11px; color: #555; } .nowrap { white-space: nowrap; }
ul.src { margin: 0; padding-left: 16px; } .notes { white-space: normal; margin-top: 4px; }
img.graph { max-width: 100%; border: 1px solid #bbb; }
figure.card { margin: 10px 0; padding: 8px; border: 1px solid #bbb; break-inside: avoid; } figure.card img { max-width: 100%; max-height: 700px; display: block; margin: 6px 0; border: 1px solid #ddd; }
.cap { font-weight: 600; } figcaption { margin: 4px 0; }
table.tl td:first-child { width: 170px; }
@media print { body { margin: 0; max-width: none; } h2 { break-after: avoid; } tr { break-inside: avoid; } a { color: #000; } }
`;
