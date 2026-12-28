import { test } from "node:test";
import assert from "node:assert/strict";
import { buildReport, pickNodes, DEFAULT_OPTS, esc, type ReportInput } from "../src/lib/report.ts";

const ent = (id: number, type: string, value: string, attrs: Record<string, string> = {}) => ({
  id, type, value, label: "", confidence: "", notes: "", attrs, x: null, y: null, created_utc: "2026-12-01T10:00:00Z",
});
const link = (id: number, src: number, dst: number, label: string, datetime_utc = "") =>
  ({ id, src, dst, type: "Relationship", label, datetime_utc, confidence: "", created_utc: "" });
const card = (id: number, kind: "photo" | "note", entities: number[], text = "") => ({
  id, kind, text, sha256: "ab".repeat(32), path: kind === "photo" ? `/cases/x/shots/${"ab".repeat(32)}.png` : "",
  source_url: kind === "photo" ? "https://github.com/ozqurex" : "", captured_utc: "2026-12-02T09:00:00Z", x: null, y: null, entities,
});

const g = {
  entities: [
    ent(1, "Username", "ozqurex"),
    ent(2, "Account", "https://github.com/ozqurex", { fullname: "Mira K", created: "2019-04-03" }),
    ent(3, "Domain", "example.org"),
    ent(4, "IP", "192.0.2.7"),
  ],
  links: [link(10, 1, 2, "has account"), link(11, 3, 4, "resolves to", "2026-11-30T08:00:00Z")],
  cards: [card(20, "photo", [2], "Profile <b>page</b>"), card(21, "note", [3], "Registered by a reseller"), card(22, "note", [], "loose note")],
};
const sources = [
  { id: 1, entity_id: 2, link_id: null, tool: "sherlock", detail: "sherlock ozqurex --csv", created_utc: "2026-12-01T10:00:00Z" },
  { id: 2, entity_id: 3, link_id: null, tool: "manual", detail: "", created_utc: "2026-12-01T10:00:00Z" },
  { id: 3, entity_id: null, link_id: 11, tool: "dig", detail: "dig example.org", created_utc: "2026-12-01T10:00:00Z" },
];
const input = (over: Partial<ReportInput> = {}): ReportInput => ({
  title: "Case <X>", question: "Who is ozqurex?", summary: "First finding.\n\nSecond & last.", g, sources, selected: [],
  opts: { ...DEFAULT_OPTS }, generated: "2026-12-28T14:30:00Z", version: "0.1.0", graphFile: "graph.png", ...over,
});

test("escapes everything that comes from the case", () => {
  assert.equal(esc(`<img src=x onerror="a">&'`), "&lt;img src=x onerror=&quot;a&quot;&gt;&amp;&#39;");
  const { html } = buildReport(input());
  assert.ok(html.includes("<h1>Case &lt;X&gt;</h1>"));
  assert.ok(html.includes("Profile &lt;b&gt;page&lt;/b&gt;"));
  assert.ok(!html.includes("<b>page</b>"));
});

test("whole case: every part, photos listed for copying, nothing from the web", () => {
  const { html, cards } = buildReport(input());
  for (const h of ["Findings", "Graph", "Nodes", "Links", "Evidence", "Timeline", "How this was found"]) assert.ok(html.includes(`<h2>${h}</h2>`), h);
  assert.deepEqual(cards, [20]);
  assert.ok(html.includes(`src="evidence/${"ab".repeat(32)}.png"`));
  assert.ok(html.includes("<p>Second &amp; last.</p>"));
  assert.ok(html.includes("loose note"), "a whole-case report has loose notes");
  assert.ok(html.includes("2019-04-03") && html.includes("2026-11-30 08:00"), "timeline from fields and dated links");
  assert.ok(html.includes("<strong>sherlock</strong> (1)"));
  assert.ok(!/<a\s|<script|https?:\/\/[^"<\s]*"/.test(html.replace(/<meta[^>]*>/g, "")), "no links, scripts or remote sources");
});

test("selected nodes, with or without neighbours, and without people", () => {
  assert.deepEqual([...pickNodes(g, [3], { ...DEFAULT_OPTS, scope: "selected", neighbours: false })], [3]);
  assert.deepEqual([...pickNodes(g, [3], { ...DEFAULT_OPTS, scope: "selected" })].sort(), [3, 4]);
  assert.deepEqual([...pickNodes(g, [], { ...DEFAULT_OPTS, people: false })].sort(), [3, 4]);

  const { html, cards } = buildReport(input({ selected: [3], opts: { ...DEFAULT_OPTS, scope: "selected" } }));
  assert.ok(html.includes("2 nodes · 1 links"));
  assert.ok(!html.includes("ozqurex</td>"), "the username is not in it");
  assert.ok(!html.includes("loose note"));
  assert.ok(html.includes("Registered by a reseller"));
  assert.deepEqual(cards, []);
});

test("parts can be left out", () => {
  const { html, cards } = buildReport(input({ summary: " ", graphFile: "", opts: { ...DEFAULT_OPTS, evidence: false, timeline: false, sources: false } }));
  for (const h of ["Findings", "Graph", "Evidence", "Timeline"]) assert.ok(!html.includes(`<h2>${h}</h2>`), h);
  assert.ok(!html.includes("Where it came from"));
  assert.deepEqual(cards, []);
});
