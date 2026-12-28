import { test } from "node:test";
import assert from "node:assert/strict";
import { parsePlace, placeOf, unwrapRing } from "../src/lib/geo.ts";

const ent = (type: string, value: string, attrs: Record<string, string> = {}) =>
  ({ id: 1, type, value, label: "", confidence: "", notes: "", attrs, x: null, y: null, created_utc: "" });

test("places from text", () => {
  assert.deepEqual(parsePlace("41.0082, 28.9784"), { lat: 41.0082, lon: 28.9784 });
  assert.deepEqual(parsePlace("41.0082 28.9784"), { lat: 41.0082, lon: 28.9784 });
  assert.deepEqual(parsePlace("33.86° S, 151.21° E"), { lat: -33.86, lon: 151.21 });
  assert.deepEqual(parsePlace("40.7 N; 74.0 W"), { lat: 40.7, lon: -74 });
  assert.equal(parsePlace("Istanbul"), null);
  assert.equal(parsePlace("95, 10"), null);
  assert.equal(parsePlace("0, 0"), null);
});

test("places from nodes", () => {
  assert.deepEqual(placeOf(ent("IP", "192.0.2.1", { Lat: "52.37", lon: "4.89", city: "Amsterdam" })), { lat: 52.37, lon: 4.89 });
  assert.deepEqual(placeOf(ent("IP", "192.0.2.1", { loc: "37.7749,-122.4194" })), { lat: 37.7749, lon: -122.4194 });
  assert.deepEqual(placeOf(ent("Location", "48.8584, 2.2945")), { lat: 48.8584, lon: 2.2945 });
  assert.equal(placeOf(ent("Location", "Paris")), null);
  assert.equal(placeOf(ent("Domain", "48.8584, 2.2945")), null);
});

test("rings across the 180° line", () => {
  assert.deepEqual(unwrapRing([[178, 65], [-179, 66], [-178, 64], [178, 65]]), [[178, 65], [181, 66], [182, 64], [178, 65]]);
  const plain = [[10, 50], [20, 50], [15, 55], [10, 50]];
  assert.deepEqual(unwrapRing(plain), plain);
  const pole = [[-180, -85], [0, -70], [180, -85], [-180, -85]];
  assert.deepEqual(unwrapRing(pole), pole);
});

import { readFileSync } from "node:fs";
import { buildGazetteer } from "../src/lib/geocode.ts";
import { findPlace } from "../src/lib/geo.ts";

test("places from names", () => {
  const gz = buildGazetteer(
    readFileSync(new URL("../src/data/places.tsv", import.meta.url), "utf8"),
    readFileSync(new URL("../src/data/countries.tsv", import.meta.url), "utf8"),
  );
  gz.middles.set("840", [39.8, -98.6]);
  const m = findPlace(ent("Location", "MALATYA"), gz)!;
  assert.equal(m.approx, "Malatya, TR");
  assert.ok(Math.abs(m.lat - 38.35) < 0.1);
  assert.match(findPlace(ent("Person", "Ada", { address: "Moda Cd. 5, Kadıköy, İstanbul" }), gz)!.approx!, /^Kadıköy, Istanbul/);
  assert.match(findPlace(ent("IP", "192.0.2.1", { city: "San Francisco", region: "California", country: "US" }), gz)!.approx!, /^San Francisco, California, US/);
  // A country alone only when asked; exact fields always win.
  assert.equal(findPlace(ent("IP", "192.0.2.1", { country: "US" }), gz), null);
  assert.equal(findPlace(ent("IP", "192.0.2.1", { country: "US" }), gz, { countries: true })!.level, "country");
  assert.equal(findPlace(ent("IP", "192.0.2.1", { lat: "1.5", lon: "2.5", city: "Paris" }), gz)!.approx, undefined);
});
