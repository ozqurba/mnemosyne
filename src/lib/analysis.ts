// Graph analysis on the board: filters, shortest path, most connected nodes, groups.
// Plain functions over the store's graph, so they run without Cytoscape.

import type { Graph } from "./api";

export type Filter = {
  /** Node types not shown. */
  hidden: string[];
  /** "" = all, "notlow" = hide low confidence, "high" = high only. */
  confidence: "" | "notlow" | "high";
  /** YYYY-MM-DD, inclusive; "" = open. Nodes by when they were added, links by their date or when added. */
  from: string;
  to: string;
};

export const NO_FILTER: Filter = { hidden: [], confidence: "", from: "", to: "" };

export const filterActive = (f: Filter) => !!(f.hidden.length || f.confidence || f.from || f.to);

function confOk(c: string, f: Filter) {
  if (f.confidence === "notlow") return c !== "low";
  if (f.confidence === "high") return c === "high";
  return true;
}

function dateOk(utc: string, f: Filter) {
  const d = (utc || "").slice(0, 10);
  if (!d) return !(f.from || f.to);
  return (!f.from || d >= f.from) && (!f.to || d <= f.to);
}

/** The part of the graph the filter lets through. Links need both ends shown. */
export function visible(g: Graph, f: Filter): Graph {
  if (!filterActive(f)) return g;
  const entities = g.entities.filter((e) => !f.hidden.includes(e.type) && confOk(e.confidence, f) && dateOk(e.created_utc, f));
  const ids = new Set(entities.map((e) => e.id));
  const links = g.links.filter(
    (l) => ids.has(l.src) && ids.has(l.dst) && confOk(l.confidence, f) && dateOk(l.datetime_utc || l.created_utc, f),
  );
  const cards = g.cards.filter((c) => !c.entities.length || c.entities.some((id) => ids.has(id)));
  return { entities, links, cards };
}

type Adj = Map<number, { to: number; link: number }[]>;

function adjacency(g: Graph): Adj {
  const adj: Adj = new Map(g.entities.map((e) => [e.id, []]));
  for (const l of g.links) {
    if (l.src === l.dst || !adj.has(l.src) || !adj.has(l.dst)) continue;
    adj.get(l.src)!.push({ to: l.dst, link: l.id });
    adj.get(l.dst)!.push({ to: l.src, link: l.id });
  }
  return adj;
}

export type Path = { nodes: number[]; links: number[] };

/** Fewest links between two nodes, in either direction. Null when they are not connected. */
export function shortestPath(g: Graph, from: number, to: number): Path | null {
  const adj = adjacency(g);
  if (!adj.has(from) || !adj.has(to)) return null;
  const prev = new Map<number, { node: number; link: number } | null>([[from, null]]);
  const queue = [from];
  for (let i = 0; i < queue.length && !prev.has(to); i++) {
    const n = queue[i];
    for (const { to: m, link } of adj.get(n)!) {
      if (prev.has(m)) continue;
      prev.set(m, { node: n, link });
      queue.push(m);
    }
  }
  if (!prev.has(to)) return null;
  const nodes = [to];
  const links: number[] = [];
  for (let p = prev.get(to); p; p = prev.get(p.node)) {
    nodes.unshift(p.node);
    links.unshift(p.link);
  }
  return { nodes, links };
}

export type Ranked = { id: number; score: number };

/** Nodes with the most links (each other node counted once). */
export function mostConnected(g: Graph, n = 10): Ranked[] {
  const adj = adjacency(g);
  return [...adj]
    .map(([id, es]) => ({ id, score: new Set(es.map((e) => e.to)).size }))
    .filter((r) => r.score > 0)
    .sort((a, b) => b.score - a.score || a.id - b.id)
    .slice(0, n);
}

/**
 * Brokers: nodes that many shortest paths pass through (betweenness, Brandes).
 * High score = removing it splits the picture; often the shared server or the middleman.
 * Scores are normalised to 0..100.
 */
export function brokers(g: Graph, n = 10): Ranked[] {
  const adj = adjacency(g);
  const ids = [...adj.keys()];
  const score = new Map(ids.map((id) => [id, 0]));
  for (const s of ids) {
    const stack: number[] = [];
    const preds = new Map<number, number[]>(ids.map((id) => [id, []]));
    const sigma = new Map(ids.map((id) => [id, 0]));
    const dist = new Map(ids.map((id) => [id, -1]));
    sigma.set(s, 1);
    dist.set(s, 0);
    const queue = [s];
    for (let i = 0; i < queue.length; i++) {
      const v = queue[i];
      stack.push(v);
      const seen = new Set<number>();
      for (const { to: w } of adj.get(v)!) {
        if (seen.has(w)) continue; // parallel links count once
        seen.add(w);
        if (dist.get(w)! < 0) {
          dist.set(w, dist.get(v)! + 1);
          queue.push(w);
        }
        if (dist.get(w) === dist.get(v)! + 1) {
          sigma.set(w, sigma.get(w)! + sigma.get(v)!);
          preds.get(w)!.push(v);
        }
      }
    }
    const delta = new Map(ids.map((id) => [id, 0]));
    while (stack.length) {
      const w = stack.pop()!;
      for (const v of preds.get(w)!) delta.set(v, delta.get(v)! + (sigma.get(v)! / sigma.get(w)!) * (1 + delta.get(w)!));
      if (w !== s) score.set(w, score.get(w)! + delta.get(w)!);
    }
  }
  const max = Math.max(0, ...score.values());
  return [...score]
    .filter(([, v]) => v > 0)
    .map(([id, v]) => ({ id, score: Math.max(1, Math.round((v / max) * 100)) }))
    .sort((a, b) => b.score - a.score || a.id - b.id)
    .slice(0, n);
}

/** Separate groups of connected nodes, largest first. Lone nodes are left out. */
export function groups(g: Graph): number[][] {
  const adj = adjacency(g);
  const seen = new Set<number>();
  const out: number[][] = [];
  for (const start of adj.keys()) {
    if (seen.has(start)) continue;
    const part = [start];
    seen.add(start);
    for (let i = 0; i < part.length; i++) {
      for (const { to } of adj.get(part[i])!) {
        if (!seen.has(to)) {
          seen.add(to);
          part.push(to);
        }
      }
    }
    if (part.length > 1) out.push(part);
  }
  return out.sort((a, b) => b.length - a.length);
}
