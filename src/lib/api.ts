import { invoke, convertFileSrc } from "@tauri-apps/api/core";
import type { RunRec, Visit } from "./leads";

export type Entity = {
  id: number;
  type: string;
  value: string;
  label: string;
  confidence: string;
  notes: string;
  attrs: Record<string, string>;
  x: number | null;
  y: number | null;
  created_utc: string;
};
export type EntityInput = Partial<Entity> & { type: string; value: string };

export type Link = {
  id: number;
  src: number;
  dst: number;
  type: string;
  label: string;
  datetime_utc: string;
  confidence: string;
  created_utc: string;
};
export type LinkInput = Partial<Link> & { src: number; dst: number };

export type Card = {
  id: number;
  kind: "photo" | "note";
  text: string;
  sha256: string;
  path: string;
  source_url: string;
  captured_utc: string;
  x: number | null;
  y: number | null;
  entities: number[];
};

export type Source = { id: number; entity_id: number | null; link_id: number | null; tool: string; detail: string; created_utc: string };
export type Graph = { entities: Entity[]; links: Link[]; cards: Card[] };
export type CaseInfo = { slug: string; title: string; question: string; dir: string; locked: boolean; note: string };
export type Position = { kind: "entity" | "card"; id: number; x: number; y: number };

export type CandEntity = {
  key: string;
  type: string;
  value: string;
  label: string;
  attrs: Record<string, string>;
  existing_id: number | null;
};
export type CandLink = { src: string; dst: string; type: string; label: string; datetime_utc: string };
export type Batch = { tool: string; detail: string; entities: CandEntity[]; links: CandLink[]; notes: string[] };
export type ImportResult = { added: number; updated: number; links: number };
export type ToolInfo = {
  id: string; name: string; accepts: string[]; available: boolean; about: string;
  /** Added by the user: a file in the tools folder. */
  custom: boolean; trusted: boolean; command: string; file: string; error: string;
  /** It connects to the target itself (a scan): asked before every run. */
  active: boolean;
};
export type ExtTarget = { id: string; name: string; firefox: boolean; found: boolean; flatpak: boolean; ready: boolean; ext_dir: string };
export type KeyInfo = { name: string; title: string; get_url: string; set: boolean; saved: string; hint: string };
export type Browser = { id: string; name: string; private: boolean; always_private: boolean; path: string };
export type RunStarted = { id: number; tool: string; value: string; command: string; dir: string };
export type RunDone = {
  id: number; tool: string; value: string; code: number | null; cancelled: boolean;
  dir: string; batch: Batch | null; error: string | null;
};

/** False when a run found nothing beyond the node it started from. */
export const batchUseful = (b: Batch) =>
  b.links.length > 0 || b.entities.some((e) => e.existing_id === null || Object.keys(e.attrs).length > 0);

export type AppInfo = { version: string; os: string; homepage: string; capture: boolean };
export type UpdateInfo = { current: string; latest: string; url: string; newer: boolean; installable: boolean };

/** A ready-made tool file that comes with the app. */
export type LibTool = {
  file: string;
  name: string;
  takes: string[];
  about: string;
  command: string;
  install: string;
  homepage: string;
  /** Who sees the value when it runs. */
  sends: string;
  /** API keys it needs: [name, saved]. */
  keys: [string, boolean][];
  /** Its program is found on this computer. */
  installed: boolean;
  /** Path of a different program of the same name, found instead. */
  other_program: string;
  /** "" not added, "same" added, "edited" a file of that name was changed. */
  added: "" | "same" | "edited";
};

export const api = {
  appInfo: () => invoke<AppInfo>("app_info"),
  updateCheck: () => invoke<UpdateInfo>("update_check"),
  /** Downloads, checks the signature, installs and restarts. */
  updateInstall: () => invoke<void>("update_install"),
  openUrl: (url: string) => invoke<void>("open_url", { url }),
  casesRoot: () => invoke<string>("cases_root"),
  caseInitial: () => invoke<string | null>("case_initial"),
  casesList: () => invoke<CaseInfo[]>("cases_list"),
  caseCreate: (title: string) => invoke<CaseInfo>("case_create", { title }),
  /** A locked case answers "PASSPHRASE" when none is given. */
  caseOpen: (slug: string, passphrase: string | null = null) => invoke<CaseInfo>("case_open", { slug, passphrase }),
  caseLock: (passphrase: string) => invoke<CaseInfo>("case_lock", { passphrase }),
  caseUnlock: (passphrase: string) => invoke<CaseInfo>("case_unlock", { passphrase }),
  caseSave: () => invoke<boolean>("case_save"),
  thirdPartyLicenses: () => invoke<string>("third_party_licenses"),
  caseUpdate: (title: string, question: string) => invoke<CaseInfo>("case_update", { title, question }),
  graph: () => invoke<Graph>("graph_get"),
  /** Photos with GPS data in their EXIF tags. */
  placesOnline: (q: string) => invoke<{ label: string; lat: number; lon: number; kind: string }[]>("places_online", { q }),
  photosGps: () => invoke<{ card: number; lat: number; lon: number }[]>("photos_gps"),
  entityUpsert: (entity: EntityInput) => invoke<Entity>("entity_upsert", { entity }),
  entityDelete: (id: number) => invoke<void>("entity_delete", { id }),
  merge: (keep: number, others: number[]) => invoke<Entity>("entities_merge", { keep, others }),
  linkUpsert: (link: LinkInput) => invoke<Link>("link_upsert", { link }),
  linkDelete: (id: number) => invoke<void>("link_delete", { id }),
  sources: (entityId: number | null, linkId: number | null) =>
    invoke<Source[]>("sources_get", { entityId, linkId }),
  /** `track`: the user moved them, so Ctrl+Z puts them back. */
  savePositions: (positions: Position[], track = false) => invoke<void>("positions_save", { positions, track }),
  undo: (redo: boolean) => invoke<string | null>("undo", { redo }),
  undoState: () => invoke<{ undo: string | null; redo: string | null }>("undo_state"),
  groupBegin: (label: string) => invoke<void>("group_begin", { label }),
  groupEnd: () => invoke<void>("group_end"),
  captureOpen: (entityId: number) => invoke<string>("capture_open", { entityId }),
  captureCancel: () => invoke<void>("capture_cancel"),
  captureTake: (lookup: boolean, save: boolean) =>
    invoke<{ card: Card; dir: string; archive_url: string; partial: boolean }>("capture_take", { lookup, save }),
  noteAdd: (text: string) => invoke<Card>("note_add", { text }),
  photoAdd: (bytes: Uint8Array, ext: string, how: string, sourceUrl = "") =>
    invoke<Card>("photo_add", bytes, {
      headers: { "x-ext": ext, "x-how": how, "x-source-url": sourceUrl },
    }),
  clipboardPaste: () => invoke<Card>("clipboard_paste"),
  cardUpdate: (id: number, text: string, sourceUrl: string) =>
    invoke<Card>("card_update", { id, text, sourceUrl }),
  cardDelete: (id: number) => invoke<void>("card_delete", { id }),
  cardLink: (cardId: number, entityId: number, on: boolean) =>
    invoke<Card>("card_link", { cardId, entityId, on }),
  tools: () => invoke<ToolInfo[]>("tools_list"),
  toolTrust: (id: string) => invoke<void>("tool_trust", { id }),
  toolsFolder: () => invoke<string>("tools_folder"),
  extTargets: () => invoke<ExtTarget[]>("extension_targets"),
  extSetup: (browser: string) => invoke<string>("extension_setup", { browser }),
  extRemove: (browser: string) => invoke<void>("extension_remove", { browser }),
  keys: () => invoke<KeyInfo[]>("keys_list"),
  keySet: (name: string, value: string) => invoke<void>("key_set", { name, value }),
  keyRemove: (name: string) => invoke<void>("key_remove", { name }),
  browsers: () => invoke<Browser[]>("browsers_list"),
  openLink: (url: string, browser: string, isPrivate: boolean) => invoke<void>("open_link", { url, browser, private: isPrivate }),
  library: () => invoke<LibTool[]>("library_list"),
  libraryAdd: (file: string, replace = false) => invoke<void>("library_add", { file, replace }),
  textExtract: (text: string, tool: string, detail: string) =>
    invoke<Batch>("text_extract", { text, tool, detail }),
  importApply: (batch: Batch) => invoke<ImportResult>("import_apply", { batch }),
  ptyOpen: (cols: number, rows: number) => invoke<number>("pty_open", { cols, rows }),
  ptyWrite: (id: number, data: string) => invoke<void>("pty_write", { id, data }),
  ptyResize: (id: number, cols: number, rows: number) => invoke<void>("pty_resize", { id, cols, rows }),
  ptyClose: (id: number) => invoke<void>("pty_close", { id }),
  toolRun: (tool: string, kind: string, value: string) => invoke<RunStarted>("tool_run", { tool, kind, value }),
  runCancel: (id: number) => invoke<void>("run_cancel", { id }),
  clipboardText: () => invoke<string>("clipboard_text"),
  clipboardSetText: (text: string) => invoke<void>("clipboard_set_text", { text }),
  /** Tables + Constellation CSV in a new exports/<time>/ folder; returns the folder. */
  exportTables: (skipPeople: boolean) => invoke<string>("export_tables", { skipPeople }),
  /** Save a picture into an export folder ("" = a new one); returns the folder. */
  exportFile: (bytes: Uint8Array, dir: string, name: string) =>
    invoke<string>("export_file", bytes, { headers: { "x-dir": dir, "x-name": name } }),
  openFolder: (path: string) => invoke<void>("open_folder", { path }),
  photoDataUrl: (path: string) => invoke<string>("photo_data_url", { path }),
  /** `photo`: a screenshot from the browser extension went on the board. */
  visits: () => invoke<Visit[]>("visits_list"),
  visitAdd: (urls: string[], entityId: number | null, reason: string) => invoke<number>("visit_add", { urls, entityId, reason }),
  visitSet: (id: number, state: Visit["state"]) => invoke<Visit>("visit_set", { id, state }),
  visitDelete: (id: number) => invoke<void>("visit_delete", { id }),
  runsDone: () => invoke<RunRec[]>("runs_done"),
  leadsIgnored: () => invoke<string[]>("leads_ignored"),
  leadsIgnore: (id: string, on: boolean) => invoke<void>("leads_ignore", { id, on }),
  sourcesAll: () => invoke<Source[]>("sources_all"),
  /** Without `text`: read it; with: save it. */
  reportSummary: (text: string | null) => invoke<string>("report_summary", { text }),
  reportWrite: (html: string, cards: number[]) => invoke<string>("report_write", { html, cards }),
  reportOpen: (path: string) => invoke<void>("report_open", { path }),
  inboxTake: () => invoke<{ file: string; batch: Batch | null; error: string | null; photo: boolean } | null>("inbox_take"),
};

/** Types left out by "Leave out people" (same list as the Rust side). */
export const PEOPLE = ["Person", "Email", "Username", "Account", "Phone"];

export const fileUrl = (path: string) => (path ? convertFileSrc(path) : "");

export const ENTITY_TYPES = [
  "Domain", "Host", "IP", "Netblock", "ASN", "URL", "Email", "Username", "Account",
  "Person", "Organisation", "Phone", "Wallet", "Hash", "Location", "Document", "Other",
];
export const LINK_TYPES = [
  "Relationship", "Network", "Communication", "Correlation", "Location", "Similarity",
  "Referenced", "Created", "Owns", "Uses",
];
export const CONFIDENCE = ["", "low", "moderate", "high"];

/** Border colour per type group, so the graph stays black and white but readable. */
export function typeColor(t: string): string {
  if (["Domain", "Host", "URL"].includes(t)) return "#1f6feb";
  if (["IP", "Netblock", "ASN"].includes(t)) return "#2da44e";
  if (["Email", "Username", "Account", "Phone"].includes(t)) return "#bf3989";
  if (["Person", "Organisation"].includes(t)) return "#d1242f";
  if (["Wallet", "Hash"].includes(t)) return "#9a6700";
  return "#57606a";
}

/** Second-level suffixes that still hold registrable domains (example.com.tr). Same idea as the Rust side. */
const TWO_PART = new Set([
  "com.tr", "org.tr", "net.tr", "gov.tr", "edu.tr", "k12.tr", "bel.tr", "av.tr", "gen.tr", "biz.tr", "info.tr", "web.tr", "tsk.tr", "pol.tr",
  "co.uk", "org.uk", "ac.uk", "gov.uk", "me.uk", "ltd.uk", "plc.uk", "net.uk",
  "com.au", "net.au", "org.au", "edu.au", "gov.au", "co.nz", "org.nz", "govt.nz",
  "co.jp", "ne.jp", "or.jp", "ac.jp", "go.jp", "co.kr", "or.kr", "com.cn", "net.cn", "org.cn", "gov.cn",
  "com.br", "net.br", "org.br", "gov.br", "com.ar", "com.mx", "com.co", "com.pe", "com.ve",
  "co.in", "net.in", "org.in", "gov.in", "ac.in", "co.za", "org.za", "gov.za", "ac.za",
  "com.sg", "com.my", "com.hk", "com.tw", "co.id", "co.il", "org.il", "ac.il", "co.th",
  "com.ua", "org.ua", "gov.ua", "com.ru", "org.ru", "com.pl", "com.eg", "com.sa", "com.pk", "com.ng",
  "gov.ir", "ac.ir", "co.ir", "com.az", "com.cy", "ac.cy", "gov.cy",
]);
export function domainOrHost(name: string): "Domain" | "Host" {
  const l = name.trim().replace(/\.$/, "").toLowerCase().split(".");
  const base = l.length >= 2 && TWO_PART.has(l.slice(-2).join(".")) ? 3 : 2;
  return l.length > base ? "Host" : "Domain";
}

/** Best guess of the node type from what was typed; null when unsure. */
export function guessType(v: string): string | null {
  const s = v.trim();
  if (!s) return null;
  if (/^\d{1,3}(\.\d{1,3}){3}\/\d{1,2}$/.test(s) || /^[0-9a-f:]+\/\d{1,3}$/i.test(s)) return "Netblock";
  if (/^\d{1,3}(\.\d{1,3}){3}$/.test(s) || (/^[0-9a-f:]+$/i.test(s) && s.includes("::"))) return "IP";
  if (/^AS\d+$/i.test(s)) return "ASN";
  if (/^[^\s@]+@[^\s@]+\.[^\s@]+$/.test(s)) return "Email";
  if (/^(https?|hxxps?):\/\//i.test(s)) return "URL";
  if (/^0x[0-9a-f]{40}$/i.test(s) || /^(bc1|[13])[a-zA-HJ-NP-Z0-9]{25,62}$/.test(s) || /^T[1-9A-HJ-NP-Za-km-z]{33}$/.test(s)) return "Wallet";
  if (/^([0-9a-f]{32}|[0-9a-f]{40}|[0-9a-f]{64})$/i.test(s)) return "Hash";
  if (/^\+?[\d\s().-]{7,}$/.test(s)) return "Phone";
  if (/^@?[\w.]{2,30}$/.test(s) && s.startsWith("@")) return "Username";
  if (/^([a-z0-9-]+\.)+[a-z]{2,}$/i.test(s)) return domainOrHost(s);
  return null;
}

export function errText(e: unknown): string {
  return typeof e === "string" ? e : e instanceof Error ? e.message : JSON.stringify(e);
}
