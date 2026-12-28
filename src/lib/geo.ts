// Where a node is, from its fields or its value. Plain functions, tested with node:test.

import type { Entity } from "./api";

export type Place = { lat: number; lon: number };

const ok = (lat: number, lon: number) =>
  Number.isFinite(lat) && Number.isFinite(lon) && Math.abs(lat) <= 90 && Math.abs(lon) <= 180 && !(lat === 0 && lon === 0);

/** "41.0082, 28.9784", "41.0082 28.9784", "41.0082;28.9784" or "41.0082° N, 28.9784° E". */
export function parsePlace(text: string): Place | null {
  const m = (text || "").trim().match(
    /^(-?\d{1,2}(?:\.\d+)?)\s*°?\s*([NS])?\s*[,; ]\s*(-?\d{1,3}(?:\.\d+)?)\s*°?\s*([EW])?$/i,
  );
  if (!m) return null;
  let lat = Number(m[1]), lon = Number(m[3]);
  if (m[2]?.toUpperCase() === "S") lat = -Math.abs(lat);
  if (m[4]?.toUpperCase() === "W") lon = -Math.abs(lon);
  return ok(lat, lon) ? { lat, lon } : null;
}

const LAT = ["lat", "latitude"];
const LON = ["lon", "lng", "long", "longitude"];
const PAIR = ["coordinates", "coords", "gps", "loc", "location", "position"];

/** Fields first (lat + lon, or one "coordinates" field), then a Location node's own value. */
export function placeOf(e: Entity): Place | null {
  const a: Record<string, string> = {};
  for (const [k, v] of Object.entries(e.attrs ?? {})) a[k.toLowerCase().trim()] = String(v);
  const la = LAT.find((k) => a[k] != null), lo = LON.find((k) => a[k] != null);
  if (la && lo) {
    const lat = parseFloat(a[la]), lon = parseFloat(a[lo]);
    if (ok(lat, lon)) return { lat, lon };
  }
  for (const k of PAIR) if (a[k] != null) { const p = parsePlace(a[k]); if (p) return p; }
  if (e.type === "Location") return parsePlace(e.value);
  return null;
}

/**
 * Rings that cross the 180° line (Russia, Fiji) jump from +180 to -180 and would be drawn
 * as a stripe across the whole map: move their western half past +180 instead.
 * Antarctica, which wraps the pole, is left as it is.
 */
export function unwrapRing(ring: number[][]): number[][] {
  let jumps = false, south = 0;
  for (let i = 0; i < ring.length; i++) {
    south = Math.min(south, ring[i][1]);
    if (i && Math.abs(ring[i][0] - ring[i - 1][0]) > 180) jumps = true;
  }
  if (!jumps || south < -60) return ring;
  return ring.map(([x, y]) => [x < 0 ? x + 360 : x, y]);
}

/** unwrapRing on every ring of a GeoJSON Polygon or MultiPolygon geometry, in place. */
export function unwrapGeometry(g: { type: string; coordinates?: any }) {
  if (g.type === "Polygon") g.coordinates = g.coordinates.map(unwrapRing);
  else if (g.type === "MultiPolygon") g.coordinates = g.coordinates.map((p: number[][][]) => p.map(unwrapRing));
  else if (g.type === "MultiLineString") g.coordinates = g.coordinates.map(unwrapRing);
  else if (g.type === "LineString") g.coordinates = unwrapRing(g.coordinates);
}
