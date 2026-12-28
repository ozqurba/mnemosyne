import { api, errText, type Batch, type CaseInfo, type Graph, type RunStarted } from "./api";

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
  graph: { entities: [], links: [], cards: [] } as Graph,
  /** In the order the user selected them (matters for "Link A → B"). */
  selection: [] as Sel[],
  toast: "",
  toastError: false,
  viewerCard: null as number | null,
  /** A photo or note being dragged from the right panel. */
  dragCard: null as { id: number; x: number; y: number; label: string } | null,
  ask: null as { message: string; ok: string; resolve: (yes: boolean) => void } | null,
  /** Candidates waiting for review before they go on the graph. */
  preview: null as Batch | null,
  /** Reviews waiting their turn (files from imports/ while another review is open). */
  queue: [] as Batch[],
  /** Bottom dock: terminals and tool runs. */
  dock: { open: false, tab: "runs" as string, height: 260, run: null as number | null },
  runs: [] as Run[],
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

export const plural = (n: number, word: string) => `${n} ${word}${n === 1 ? "" : "s"}`;

export async function reload() {
  if (!app.caseInfo) return;
  try {
    app.graph = await api.graph();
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
