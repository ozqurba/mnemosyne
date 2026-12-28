import { api, errText, type Batch, type CaseInfo, type Entity, type Graph, type RunStarted, type ToolInfo } from "./api";
import { NO_FILTER, type Filter } from "./analysis";

export type Run = RunStarted & {
  lines: { text: string; err: boolean }[];
  state: "running" | "done" | "failed" | "cancelled";
  started: number;
  ended: number | null;
  error: string | null;
  batch: Batch | null;
};

export type Sel = { kind: "entity" | "link" | "card"; id: number };

export const app = $state({
  caseInfo: null as CaseInfo | null,
  /** Centre of the window: the link graph or the map. */
  view: "graph" as "graph" | "map",
  /** A web page open in the capture window. */
  capture: null as { entity: number; url: string; state: "loading" | "loaded" | "saving" } | null,
  /** What the graph shows (nothing is deleted by a filter). */
  filter: { ...NO_FILTER } as Filter,
  /** A path or group drawn in red; everything else fades. */
  highlight: null as { nodes: number[]; links: number[]; label: string; kind: "path" | "group" } | null,
  /** What Ctrl+Z and Ctrl+Shift+Z would do now. */
  undo: { undo: null, redo: null } as { undo: string | null; redo: string | null },
  graph: { entities: [], links: [], cards: [] } as Graph,
  /** In the order the user selected them (matters for "Link A → B"). */
  selection: [] as Sel[],
  toast: "",
  toastError: false,
  viewerCard: null as number | null,
  /** A photo or note being dragged from the right panel. */
  dragCard: null as { id: number; x: number; y: number; label: string } | null,
  ask: null as { message: string; ok: string; resolve: (yes: boolean) => void } | null,
  /** The passphrase question for a locked case. */
  pass: null as { title: string; message: string; error: string; confirm: boolean; ok: string; resolve: (v: string | null) => void } | null,
  /** The "Open links in" chooser is open; resolves with false when cancelled. */
  /** The API keys page is open. */
  keysOpen: false,
  /** The browser extension page is open. */
  extOpen: false,
  pickBrowser: null as { resolve: (chosen: boolean) => void } | null,
  /** Candidates waiting for review before they go on the graph. */
  preview: null as Batch | null,
  /** Reviews waiting their turn (files from imports/ while another review is open). */
  queue: [] as Batch[],
  /** Bottom dock: terminals and tool runs. */
  dock: { open: false, tab: "runs" as string, height: 260, run: null as number | null },
  runs: [] as Run[],
  /** Bumped when Leads should look again (a run ended, a page came in). */
  leadsTick: 0,
});

let toastTimer: ReturnType<typeof setTimeout> | undefined;
export function toast(msg: string, error = false) {
  app.toast = msg;
  app.toastError = error;
  clearTimeout(toastTimer);
  toastTimer = setTimeout(() => (app.toast = ""), error ? 6000 : 2500);
}

/** In-app yes/no question (the WebKit confirm() box shows a "JavaScript - localhost" title). */
export function ask(message: string, ok = "Delete"): Promise<boolean> {
  return new Promise((resolve) => {
    app.ask = { message, ok, resolve: (yes) => { app.ask = null; resolve(yes); } };
  });
}

/** Ask a passphrase (twice with `confirm`). Null when cancelled. */
export function askPass(o: { title: string; message?: string; error?: string; confirm?: boolean; ok?: string }): Promise<string | null> {
  return new Promise((resolve) => {
    app.pass = {
      title: o.title, message: o.message ?? "", error: o.error ?? "", confirm: !!o.confirm, ok: o.ok ?? "Open",
      resolve: (v) => { app.pass = null; resolve(v); },
    };
  });
}

/** Ask which browser opens links (and remember it). */
export function chooseBrowser(): Promise<boolean> {
  return new Promise((resolve) => {
    app.pickBrowser = { resolve: (chosen) => { app.pickBrowser = null; resolve(chosen); } };
  });
}

export const linkPrefs = () => ({
  browser: localStorage.getItem("browser") ?? "",
  name: localStorage.getItem("browser-name") ?? "",
  private: localStorage.getItem("browser-private") !== "0",
});

/** Open a web page in the browser the user picked; asks the first time. */
export async function openLink(url: string) {
  if (!linkPrefs().browser && !(await chooseBrowser())) return;
  const p = linkPrefs();
  try {
    await api.openLink(url, p.browser, p.private);
    toast(`Opened in ${p.browser === "system" ? "the default browser" : p.name}${p.private && p.browser !== "system" ? " (private)" : ""}`);
  } catch (e) {
    toast(errText(e), true);
  }
}

export const plural = (n: number, word: string) => `${n} ${word}${n === 1 ? "" : "s"}`;

export async function reload() {
  if (!app.caseInfo) return;
  try {
    app.graph = await api.graph();
    app.undo = await api.undoState();
    const alive = (s: Sel) =>
      s.kind === "entity" ? app.graph.entities.some((e) => e.id === s.id)
      : s.kind === "link" ? app.graph.links.some((l) => l.id === s.id)
      : app.graph.cards.some((c) => c.id === s.id);
    app.selection = app.selection.filter(alive);
  } catch (e) {
    toast(errText(e), true);
  }
}

/** Run an action, show its error as a toast, reload the graph after. */
/** Ctrl+Z (or with `redo`, Ctrl+Shift+Z). */
export async function undoRedo(redo = false) {
  if (!app.caseInfo) return;
  try {
    const label = await api.undo(redo);
    await reload();
    if (label) toast(`${redo ? "Redone" : "Undone"}: ${label}`);
    else toast(redo ? "Nothing to redo" : "Nothing to undo");
  } catch (e) {
    toast(errText(e), true);
    await reload();
  }
}

export async function act<T>(fn: () => Promise<T>, ok?: string): Promise<T | undefined> {
  try {
    const r = await fn();
    await reload();
    if (ok) toast(ok);
    return r;
  } catch (e) {
    toast(errText(e), true);
    return undefined;
  }
}

export const entityById = (id: number) => app.graph.entities.find((e) => e.id === id);
export const cardById = (id: number) => app.graph.cards.find((c) => c.id === id);
export const nameOf = (id: number) => {
  const e = entityById(id);
  return e ? e.label || e.value : `#${id}`;
};

export function select(s: Sel[], ) {
  app.selection = s;
}

/** Start a tool on a node: asks first for a scan, or for a tool file not approved yet. */
export async function runToolOn(t: ToolInfo, e: Entity): Promise<boolean> {
  if (t.active) {
    const yes = await ask(
      `${t.name} connects to ${e.value} itself, from your IP address (or VPN). The target can see and log it.\n\nScan only what you may scan.`,
      `Run ${t.name}`,
    );
    if (!yes) return false;
  }
  if (t.custom && !t.trusted) {
    const yes = await ask(
      `Run a tool from your tools folder?\n\n${t.file}\n\nIt runs this on your computer, with the node's value in place of {value}:\n\n${t.command}\n\nOnly approve files you wrote or have read. If the file changes, you are asked again.`,
      "Approve and run",
    );
    if (!yes) return false;
    try {
      await api.toolTrust(t.id);
    } catch (x) {
      toast(errText(x), true);
      return false;
    }
  }
  try {
    const r = await api.toolRun(t.id, e.type, e.value);
    app.runs.push({ ...r, lines: [], state: "running", started: Date.now(), ended: null, error: null, batch: null });
    app.dock.open = true;
    app.dock.tab = "runs";
    app.dock.run = r.id; // show the new run's output
    return true;
  } catch (x) {
    toast(errText(x), true);
    return false;
  }
}
