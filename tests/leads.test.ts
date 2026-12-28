import { test } from "node:test";
import assert from "node:assert/strict";
import { findLeads, sortLeads, urlKey, type RunRec, type Visit } from "../src/lib/leads.ts";

let id = 0;
const ent = (type: string, value: string, attrs: Record<string, string> = {}) => ({
  id: ++id, type, value, label: "", confidence: "", notes: "", attrs, x: null, y: null, created_utc: "",
});
const link = (src: number, dst: number) => ({ id: ++id, src, dst, type: "Relationship", label: "", datetime_utc: "", confidence: "", created_utc: "" });
const rules = (l: { rule: string }[]) => l.map((x) => x.rule).sort();

test("same page however it is written", () => {
  assert.equal(urlKey("http://WWW.GitHub.com/ozqurex/#top"), "github.com/ozqurex");
  assert.equal(urlKey("https://github.com/ozqurex/?tab=repos"), "github.com/ozqurex?tab=repos");
  assert.equal(urlKey("https://example.org/"), "example.org");
  assert.equal(urlKey("file:///etc/passwd"), null);
});

test("username and email leads go away once the tool ran", () => {
  const u = ent("Username", "ozqurex");
  const m = ent("Email", "ozqurex@example.org");
  const g = { entities: [u, m], links: [link(u.id, m.id)], cards: [] };
  assert.deepEqual(rules(findLeads(g, [], [])), ["Email not checked", "Username not searched"],
    "no 'handle in email': the username is already a node");

  const runs: RunRec[] = [
    { tool: "maigret", value: "@OzqureX", from_folder: false },
    { tool: "holehe", value: "ozqurex_example.org", from_folder: true }, // an old run: only its folder name
  ];
  assert.deepEqual(findLeads(g, runs, []), []);
});

test("handle hidden in an email, but not info@ or digits", () => {
  const a = ent("Email", "mira.k+news@example.org");
  const b = ent("Email", "info@example.org");
  const c = ent("Email", "12345@example.org");
  const runs = ["mira.k+news@example.org", "info@example.org", "12345@example.org"].map((value) => ({ tool: "holehe", value, from_folder: false }));
  const g = { entities: [a, b, c], links: [link(a.id, b.id), link(b.id, c.id)], cards: [] };
  const l = findLeads(g, runs, []);
  assert.equal(l.length, 1);
  assert.deepEqual(l[0].action, { kind: "add", from: a.id, type: "Username", value: "mira.k", label: "name in email" });
});

test("same avatar on two profiles that are not linked", () => {
  const u = ent("Username", "ozqurex");
  const gh = ent("Account", "https://github.com/ozqurex", { image: "https://cdn.example/a.png", read_utc: "x" });
  const gl = ent("Account", "https://gitlab.com/oz", { avatar: "https://cdn.example/a.png", read_utc: "x" });
  const runs = [{ tool: "sherlock", value: "ozqurex", from_folder: false }];
  const g = { entities: [u, gh, gl], links: [link(u.id, gh.id), link(u.id, gl.id)], cards: [] };
  const l = findLeads(g, runs, []);
  assert.deepEqual(rules(l), ["Same avatar"]);
  assert.deepEqual(l[0].nodes, [gh.id, gl.id]);
  assert.equal(l[0].action.kind, "link");

  // Linked to each other: nothing left to say.
  g.links.push(link(gh.id, gl.id));
  assert.deepEqual(findLeads(g, runs, []), []);
});

test("profiles never opened go to the visit list, unless already there or pinned", () => {
  const u = ent("Username", "ozqurex");
  const a = ent("Account", "https://github.com/ozqurex");
  const b = ent("Account", "https://gitlab.com/ozqurex");
  const c = ent("Account", "https://x.example/ozqurex");
  const runs = [{ tool: "sherlock", value: "ozqurex", from_folder: false }];
  const g = {
    entities: [u, a, b, c], links: [link(u.id, a.id), link(u.id, b.id), link(u.id, c.id)],
    cards: [{ id: 1, kind: "photo" as const, text: "", sha256: "", path: "", source_url: "", captured_utc: "", x: null, y: null, entities: [c.id] }],
  };
  const visits: Visit[] = [{ id: 1, url: "http://www.github.com/ozqurex/", entity_id: null, reason: "", state: "done", added_utc: "", done_utc: "" }];
  const l = findLeads(g, runs, visits);
  assert.equal(l.length, 1);
  assert.deepEqual(l[0].action, { kind: "visit", pages: [{ url: "https://gitlab.com/ozqurex", node: b.id }] });
});

test("alone, people without evidence, lookups; sorted with new ground first", () => {
  const p = ent("Person", "Mira K");
  const d = ent("Domain", "example.org");
  const ip = ent("IP", "192.0.2.7");
  const e = ent("Email", "mira@example.org");
  const g = { entities: [p, d, ip, e], links: [link(d.id, ip.id)], cards: [] };
  const l = sortLeads(findLeads(g, [{ tool: "dig", value: "example.org", from_folder: false }], []));
  assert.deepEqual(rules(l), ["Email not checked", "Handle in an email", "IP not looked up", "No evidence", "Not linked", "Not linked"]);
  assert.equal(l[0].rule, "Handle in an email");
  assert.equal(new Set(l.map((x) => x.id)).size, l.length, "ids are unique");
});
