import { test } from "node:test";
import assert from "node:assert/strict";
import { timeline, datesIn } from "../src/lib/timeline.ts";
import type { Graph } from "../src/lib/api.ts";

const ent = (id: number, value: string, attrs: Record<string, string> = {}, created = "2026-12-01T10:00:00Z") =>
  ({ id, type: "Domain", value, label: "", confidence: "", notes: "", attrs, x: null, y: null, created_utc: created });

test("dates in field text", () => {
  assert.deepEqual(datesIn("2015-02-25; 2010-07-09"), ["2015-02-25", "2010-07-09"]);
  assert.deepEqual(datesIn("seen 2024-03-01T09:30:00Z"), ["2024-03-01T09:30:00"]);
  assert.deepEqual(datesIn("v=spf1 -all; 1234-99-99 2015-13-01"), []);
});

test("events in time order", () => {
  const g: Graph = {
    entities: [ent(1, "a.org", { created: "2015-02-25; 2010-07-09" }), ent(2, "b.org")],
    links: [
      { id: 7, src: 1, dst: 2, type: "", label: "redirects to", datetime_utc: "2020-05-01T12:00:00Z", confidence: "", created_utc: "" },
      { id: 8, src: 2, dst: 1, type: "", label: "no date", datetime_utc: "", confidence: "", created_utc: "" },
    ],
    cards: [{ id: 3, kind: "photo", text: "Web capture: A\nhttps://a.org/", sha256: "", path: "", source_url: "", captured_utc: "2026-12-28T11:04:38Z", x: null, y: null, entities: [1] }],
  };
  const t = timeline(g, { added: false });
  assert.deepEqual(t.map((e) => [e.when, e.kind]), [
    ["2010-07-09", "field"],
    ["2015-02-25", "field"],
    ["2020-05-01T12:00:00", "link"],
    ["2026-12-28T11:04:38", "evidence"],
  ]);
  assert.equal(t[2].text, "a.org → redirects to → b.org");
  assert.deepEqual(t[2].entities, [1, 2]);
  assert.equal(t[3].text, "Photo: Web capture: A");
  assert.equal(timeline(g, { added: true }).filter((e) => e.kind === "added").length, 2);
});
