// Run: npm test (Node 22.18+ runs TypeScript directly).
import { test } from "node:test";
import assert from "node:assert/strict";
import { visible, shortestPath, mostConnected, brokers, groups, NO_FILTER } from "../src/lib/analysis.ts";

const ent = (id: number, type = "Domain", confidence = "", created_utc = "2026-12-01T10:00:00Z") =>
  ({ id, type, value: `n${id}`, label: "", confidence, notes: "", attrs: {}, x: 0, y: 0, created_utc }) as any;
const link = (id: number, src: number, dst: number, confidence = "", datetime_utc = "") =>
  ({ id, src, dst, type: "Relationship", label: "", datetime_utc, confidence, created_utc: "2026-12-01T10:00:00Z" }) as any;

// 1 - 2 - 3 - 4 (a chain), 3 - 5, and 6 - 7 apart; 8 alone.
const g = {
  entities: [ent(1), ent(2, "IP"), ent(3, "IP", "low"), ent(4), ent(5, "Email"), ent(6), ent(7, "Domain", "", "2026-12-20T00:00:00Z"), ent(8)],
  links: [link(10, 1, 2), link(11, 2, 3), link(12, 4, 3), link(13, 3, 5, "high"), link(14, 6, 7), link(15, 2, 1)],
  cards: [],
} as any;

test("shortest path ignores direction and finds the fewest links", () => {
  assert.deepEqual(shortestPath(g, 1, 4), { nodes: [1, 2, 3, 4], links: [10, 11, 12] });
  assert.deepEqual(shortestPath(g, 4, 4), { nodes: [4], links: [] });
  assert.equal(shortestPath(g, 1, 6), null);
});

test("filters hide types, low confidence and dates, and the links that need them", () => {
  const v = visible(g, { ...NO_FILTER, confidence: "notlow" });
  assert.ok(!v.entities.some((e) => e.id === 3));
  assert.equal(shortestPath(v, 1, 4), null);
  assert.deepEqual(visible(g, { ...NO_FILTER, hidden: ["IP"] }).links.map((l) => l.id), [14]);
  assert.deepEqual(visible(g, { ...NO_FILTER, from: "2026-12-15" }).entities.map((e) => e.id), [7]);
  assert.equal(visible(g, NO_FILTER), g);
});

test("most connected counts each neighbour once", () => {
  assert.deepEqual(mostConnected(g, 2), [{ id: 3, score: 3 }, { id: 2, score: 2 }]);
});

test("brokers rank the node that joins the chain highest", () => {
  const b = brokers(g, 3);
  assert.equal(b[0].id, 3);
  assert.equal(b[0].score, 100);
  assert.ok(b.every((r) => ![1, 4, 5, 6, 7, 8].includes(r.id)));
});

test("groups are connected parts, largest first, without lone nodes", () => {
  assert.deepEqual(groups(g).map((p) => p.sort()), [[1, 2, 3, 4, 5], [6, 7]]);
});
