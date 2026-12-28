import { test } from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { buildGazetteer, lookup, suggest, fold } from "../src/lib/geocode.ts";

const gz = buildGazetteer(
  readFileSync(new URL("../src/data/places.tsv", import.meta.url), "utf8"),
  readFileSync(new URL("../src/data/countries.tsv", import.meta.url), "utf8"),
);
gz.middles.set("792", [39, 35]);
const top = (q: string, h = {}) => lookup(gz, q, h)[0];

test("fold", () => {
  assert.equal(fold("İSTANBUL Kadıköy"), "istanbul kadikoy");
  assert.equal(fold("Pütürge"), "puturge");
});

test("towns by name", () => {
  assert.match(top("Malatya").label, /^Malatya, TR/);
  assert.match(top("malatya").label, /^Malatya, TR/);
  assert.match(top("Paris").label, /^Paris, .*FR$/);
  assert.match(top("Pütürge").label, /^Pütürge, Malatya, TR/);
  assert.match(top("puturge").label, /^Pütürge/);
});

test("district with its city beats the bigger namesake", () => {
  assert.match(top("Kadıköy, İstanbul").label, /^Kadıköy, Istanbul, TR/);
  assert.match(top("Kadıköy İstanbul").label, /^Kadıköy, Istanbul, TR/);
  assert.match(top("Caferağa Mah. Moda Cd. No:12, Kadıköy/İstanbul").label, /Istanbul, TR/);
  assert.match(top("Beşiktaş, Ardahan").label, /^Beşiktaş, Ardahan, TR/);
});

test("country hints", () => {
  assert.match(top("Paris", { country: "US" }).label, /US$/);
  assert.match(top("San Francisco", { region: "California", country: "US" }).label, /^San Francisco, California, US/);
  const t = top("Turkey");
  assert.equal(t.level, "country");
  assert.equal(top("Türkiye").label, "Turkey");
});

test("nothing for noise", () => {
  assert.equal(lookup(gz, "No: 12").length, 0);
  assert.equal(lookup(gz, "").length, 0);
});

test("suggestions", () => {
  const s = suggest(gz, "malat");
  assert.ok(s.some((m) => m.label.startsWith("Malatya, TR")));
});
