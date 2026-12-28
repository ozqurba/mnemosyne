// Everything on the board that has a date, in time order.

import type { Entity, Graph } from "./api";

export type EventKind = "link" | "field" | "evidence" | "added";

export type TimeEvent = {
  /** Sortable: "YYYY-MM-DD" or "YYYY-MM-DDTHH:MM[:SS]". */
  when: string;
  kind: EventKind;
  text: string;
  /** Nodes to show when the event is clicked. */
  entities: number[];
  link?: number;
  card?: number;
};

const DATE = /\b((?:19|20)\d\d)-(0[1-9]|1[0-2])-(0[1-9]|[12]\d|3[01])(?:[T ]([01]\d|2[0-3]):([0-5]\d)(?::([0-5]\d))?)?/g;

/** Dates written in a text, e.g. a whois "created" field: "2015-02-25; 2010-07-09". */
export function datesIn(text: string): string[] {
  const out: string[] = [];
  for (const m of text.matchAll(DATE)) {
    let d = `${m[1]}-${m[2]}-${m[3]}`;
    if (m[4]) d += `T${m[4]}:${m[5]}${m[6] ? ":" + m[6] : ""}`;
    if (!out.includes(d)) out.push(d);
  }
  return out;
}

/** "2026-12-28T11:04:38Z" → "2026-12-28T11:04:38"; anything without a date → "". */
function norm(utc: string): string {
  return datesIn(utc || "")[0] ?? "";
}

export const nameOf = (e: Entity | undefined) => (e ? e.label || e.value : "?");

export function timeline(g: Graph, opts: { added: boolean }): TimeEvent[] {
  const byId = new Map(g.entities.map((e) => [e.id, e]));
  const out: TimeEvent[] = [];
  for (const l of g.links) {
    const when = norm(l.datetime_utc);
    if (!when) continue;
    const what = l.label || l.type || "linked to";
    out.push({ when, kind: "link", text: `${nameOf(byId.get(l.src))} → ${what} → ${nameOf(byId.get(l.dst))}`, entities: [l.src, l.dst], link: l.id });
  }
  for (const e of g.entities) {
    for (const [k, v] of Object.entries(e.attrs ?? {})) {
      for (const when of datesIn(v)) out.push({ when, kind: "field", text: `${nameOf(e)}: ${k}`, entities: [e.id] });
    }
    if (opts.added) {
      const when = norm(e.created_utc);
      if (when) out.push({ when, kind: "added", text: `${e.type} ${nameOf(e)} added to the board`, entities: [e.id] });
    }
  }
  for (const c of g.cards) {
    const when = norm(c.captured_utc);
    if (!when) continue;
    const first = (c.text || "").split("\n")[0].trim();
    const text = first || (c.kind === "photo" ? "Photo" : "Note");
    out.push({ when, kind: "evidence", text: c.kind === "photo" && first ? `Photo: ${first}` : text, entities: [...c.entities], card: c.id });
  }
  return out.sort((a, b) => (a.when < b.when ? -1 : a.when > b.when ? 1 : a.text.localeCompare(b.text)));
}
