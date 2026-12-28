// Leads (M18): plain rules that point at what was missed in a case. Each lead says what
// was not done yet and offers the next step; nothing runs or opens by itself.
// Pure functions over the graph, so they are tested without the app.

import type { Entity, Graph } from "./api";
import { linksOf } from "./links.ts";

export type RunRec = { tool: string; value: string; from_folder: boolean };
export type Visit = { id: number; url: string; entity_id: number | null; reason: string; state: "todo" | "done" | "skipped"; added_utc: string; done_utc: string };

export type LeadAction =
  /** Run one of these tools on the node (the first one installed is offered). */
  | { kind: "tool"; node: number; tools: string[] }
  /** Put these pages on the visit list. */
  | { kind: "visit"; pages: { url: string; node: number }[] }
  /** Add a node and link it to `from`. */
  | { kind: "add"; from: number; type: string; value: string; label: string }
  /** Link the nodes to each other. */
  | { kind: "link"; nodes: number[]; label: string }
  /** Nothing to do for you: select the node and look. */
  | { kind: "look"; node: number };

export type Lead = {
  /** Stable while the reason holds: used to put a lead aside. */
  id: string;
  rule: string;
  title: string;
  why: string;
  nodes: number[];
  action: LeadAction;
};

/** Same page however written (same rules as the Rust side, `visits::url_key`). */
export function urlKey(url: string): string | null {
  const m = url.trim().match(/^https?:\/\/(.*)$/i);
  if (!m) return null;
  const rest = m[1].split("#")[0];
  const i = rest.search(/[/?]/);
  let host = (i < 0 ? rest : rest.slice(0, i)).toLowerCase();
  let path = i < 0 ? "" : rest.slice(i);
  host = host.replace(/^www\./, "").replace(/\.$/, "");
  if (!host || /\s/.test(host)) return null;
  path = path.replace(/\/+$/, "");
  path = path.endsWith("/?") ? path.slice(0, -2) : path.replace("/?", "?");
  return host + path;
}

/** How a run folder writes a value (runner.rs): other characters become "_", cut at 40. */
const folderSafe = (v: string) => v.replace(/[^A-Za-z0-9.-]/g, "_").slice(0, 40);

/** Tools that answer the question each rule asks. Older runs only have the tool's name. */
const SEARCH_USER = ["sherlock", "maigret", "spiderfoot"];
const CHECK_EMAIL = ["holehe", "x:hibp", "have_i_been_pwned", "spiderfoot"];
const LOOKUP_DOMAIN = ["dig", "whois"];
const LOOKUP_IP = ["whois", "x:shodan-internetdb", "shodan_internetdb", "x:ip-location", "ip_location", "x:greynoise", "greynoise", "x:abuseipdb", "abuseipdb"];

function ran(runs: RunRec[], tools: string[], value: string): boolean {
  const v = value.trim().replace(/^@/, "").toLowerCase();
  return runs.some((r) => {
    if (!tools.includes(r.tool.toLowerCase())) return false;
    return r.from_folder ? r.value.toLowerCase() === folderSafe(v).toLowerCase() : r.value.trim().replace(/^@/, "").toLowerCase() === v;
  });
}

/** Mailbox names that are not a person's handle. */
const GENERIC_LOCAL = new Set(["info", "contact", "admin", "support", "hello", "mail", "office", "sales", "noreply", "no-reply", "webmaster", "abuse", "security", "help", "team", "postmaster", "hostmaster", "billing", "press", "jobs"]);

/** Fields that say who is behind an account; the same value on two accounts is worth a look. */
const SAME_FIELDS: Record<string, string> = {
  image: "avatar", avatar: "avatar", avatar_url: "avatar", profile_image: "avatar", photo: "avatar",
  fullname: "name", name: "name", author: "name", display_name: "name",
  location: "location", email_recovery: "recovery email", phone: "phone",
};

const PROFILE_TYPES = ["Account", "URL", "Username", "Person", "Email"];

export function findLeads(g: Graph, runs: RunRec[], visits: Visit[]): Lead[] {
  const out: Lead[] = [];
  const name = (e: Entity) => e.label || e.value;
  const linked = new Map<number, Set<number>>(g.entities.map((e) => [e.id, new Set()]));
  for (const l of g.links) {
    linked.get(l.src)?.add(l.dst);
    linked.get(l.dst)?.add(l.src);
  }
  const pinned = new Set(g.cards.flatMap((c) => c.entities));
  const has = (type: string, value: string) => g.entities.some((e) => e.type === type && e.value.toLowerCase() === value.toLowerCase());

  for (const e of g.entities) {
    // 1. A username only searched where it was found.
    if (e.type === "Username" && !ran(runs, SEARCH_USER, e.value)) {
      out.push({
        id: `user-search|${e.value.toLowerCase()}`, rule: "Username not searched", nodes: [e.id],
        title: `Search other sites for ${e.value}`,
        why: "People reuse handles. Sherlock or Maigret has not run on this one yet.",
        action: { kind: "tool", node: e.id, tools: ["maigret", "sherlock"] },
      });
    }
    if (e.type === "Email") {
      // 2. An email never checked.
      if (!ran(runs, CHECK_EMAIL, e.value)) {
        out.push({
          id: `email-check|${e.value.toLowerCase()}`, rule: "Email not checked", nodes: [e.id],
          title: `Check where ${e.value} is registered`,
          why: "Holehe (or Have I Been Pwned) has not run on this address yet.",
          action: { kind: "tool", node: e.id, tools: ["holehe", "x:hibp"] },
        });
      }
      // 3. The name before @ is often the handle.
      const local = e.value.split("@")[0].toLowerCase().replace(/\+.*$/, "");
      if (local.length >= 3 && !GENERIC_LOCAL.has(local) && /^[a-z0-9._-]+$/.test(local) && !/^\d+$/.test(local) && !has("Username", local)) {
        out.push({
          id: `email-user|${local}`, rule: "Handle in an email", nodes: [e.id],
          title: `Try ${local} as a username`,
          why: `${e.value} starts with "${local}"; there is no Username node for it.`,
          action: { kind: "add", from: e.id, type: "Username", value: local, label: "name in email" },
        });
      }
    }
    // 4. A domain or host with no DNS or whois look.
    if ((e.type === "Domain" || e.type === "Host") && !ran(runs, LOOKUP_DOMAIN, e.value)) {
      out.push({
        id: `domain-lookup|${e.value.toLowerCase()}`, rule: "Domain not looked up", nodes: [e.id],
        title: `Look up ${e.value}`,
        why: "No dig or whois yet: records and registration often lead to other domains, mail hosts and owners.",
        action: { kind: "tool", node: e.id, tools: ["dig", "whois"] },
      });
    }
    // 5. An IP with no passive look.
    if (e.type === "IP" && !ran(runs, LOOKUP_IP, e.value)) {
      out.push({
        id: `ip-lookup|${e.value}`, rule: "IP not looked up", nodes: [e.id],
        title: `Look up ${e.value}`,
        why: "No whois or other passive lookup yet: who owns the network, and what else is on it.",
        action: { kind: "tool", node: e.id, tools: ["whois", "x:shodan-internetdb", "x:ip-location"] },
      });
    }
    // 6. Alone on the board.
    if (!linked.get(e.id)?.size && !pinned.has(e.id)) {
      out.push({
        id: `alone|${e.type}|${e.value.toLowerCase()}`, rule: "Not linked", nodes: [e.id],
        title: `${name(e)} is not linked to anything`,
        why: "Say how it came into the case, or remove it if it does not belong.",
        action: { kind: "look", node: e.id },
      });
    }
    // 7. A person with nothing to back them up.
    if (e.type === "Person" && !pinned.has(e.id)) {
      out.push({
        id: `person-evidence|${e.value.toLowerCase()}`, rule: "No evidence", nodes: [e.id],
        title: `No photo or note on ${name(e)}`,
        why: "Pin a screenshot or a note that shows where this person was found.",
        action: { kind: "look", node: e.id },
      });
    }
  }

  // 8. The same avatar, name or location on profiles that are not linked to each other.
  const byField = new Map<string, { what: string; value: string; ids: number[] }>();
  for (const e of g.entities) {
    if (!PROFILE_TYPES.includes(e.type)) continue;
    for (const [k, raw] of Object.entries(e.attrs ?? {})) {
      const what = SAME_FIELDS[k.toLowerCase()];
      const value = String(raw).trim();
      if (!what || value.length < 3 || /^(none|null|n\/a|unknown|-)$/i.test(value)) continue;
      const key = `${what}|${what === "avatar" ? value : value.toLowerCase()}`;
      const slot = byField.get(key) ?? { what, value, ids: [] };
      if (!slot.ids.includes(e.id)) slot.ids.push(e.id);
      byField.set(key, slot);
    }
  }
  for (const [key, s] of byField) {
    if (s.ids.length < 2 || s.ids.length > 12) continue; // a dozen sharing "London" is noise
    const apart = s.ids.some((a) => s.ids.some((b) => a < b && !linked.get(a)?.has(b)));
    if (!apart) continue;
    const names = s.ids.map((id) => g.entities.find((e) => e.id === id)!).map(name);
    out.push({
      id: `same|${key}`, rule: s.what === "avatar" ? "Same avatar" : `Same ${s.what}`, nodes: s.ids,
      title: s.what === "avatar" ? `Same avatar on ${s.ids.length} profiles` : `Same ${s.what} "${s.value.slice(0, 40)}" on ${s.ids.length} profiles`,
      why: `${names.slice(0, 4).join(", ")}${names.length > 4 ? "…" : ""}: maybe one person. Check before linking.`,
      action: { kind: "link", nodes: s.ids, label: `same ${s.what}` },
    });
  }

  // 9. Profiles found by a tool but never opened by you.
  const listed = new Set(visits.map((v) => urlKey(v.url)));
  const pages: { url: string; node: number }[] = [];
  for (const e of g.entities) {
    if (e.type !== "Account" && e.type !== "URL") continue;
    if (pinned.has(e.id) || e.attrs?.read_utc) continue; // a screenshot or a read from the extension
    const url = linksOf(e)[0];
    if (url && !listed.has(urlKey(url))) pages.push({ url, node: e.id });
  }
  if (pages.length) {
    out.push({
      id: `unvisited|${pages.length}`, rule: "Never opened", nodes: pages.map((p) => p.node),
      title: `${pages.length} profile${pages.length === 1 ? "" : "s"} never opened`,
      why: "Tools only say a page exists. Open it, read it with the extension, keep a screenshot.",
      action: { kind: "visit", pages },
    });
  }
  return out;
}

/** Leads in the order worth working: the ones that open new ground first. */
const ORDER = ["Same avatar", "Handle in an email", "Username not searched", "Email not checked", "Never opened", "Domain not looked up", "IP not looked up"];
export function sortLeads(leads: Lead[]): Lead[] {
  const rank = (l: Lead) => {
    const i = ORDER.indexOf(l.rule);
    return i >= 0 ? i : l.rule.startsWith("Same ") ? 0.5 : ORDER.length;
  };
  return [...leads].sort((a, b) => rank(a) - rank(b));
}
