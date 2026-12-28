<script lang="ts">
  import BrowserPick from "./lib/BrowserPick.svelte";
  import KeysDialog from "./lib/KeysDialog.svelte";
  import ExtensionDialog from "./lib/ExtensionDialog.svelte";
  import { onMount } from "svelte";
  import { api, errText, type CaseInfo } from "./lib/api";
  import { app, reload, toast, act, undoRedo, askPass } from "./lib/state.svelte";
  import Graph from "./lib/Graph.svelte";
  import LeftPanel from "./lib/LeftPanel.svelte";
  import RightPanel from "./lib/RightPanel.svelte";
  import Viewer from "./lib/Viewer.svelte";
  import Dock from "./lib/Dock.svelte";
  import ImportPreview from "./lib/ImportPreview.svelte";
  import CaptureBar from "./lib/CaptureBar.svelte";
  import About from "./lib/About.svelte";
  import PassDialog from "./lib/PassDialog.svelte";
  import { listen } from "@tauri-apps/api/event";
  import { batchUseful, type RunDone, type Batch } from "./lib/api";

  let cases = $state<CaseInfo[]>([]);
  let root = $state("");
  let newTitle = $state("");
  let showCases = $state(false);
  let clock = $state("");

  // Panel widths: saved by the user, else a share of the window. The graph always keeps room.
  let winW = $state(window.innerWidth);
  let leftPref = $state(Number(localStorage.getItem("w-left")) || 0);
  let rightPref = $state(Number(localStorage.getItem("w-right")) || 0);
  const fitPanels = (w: number) => {
    let l = leftPref || Math.round(w * 0.22);
    let r = rightPref || Math.round(w * 0.24);
    l = Math.max(180, l); r = Math.max(200, r);
    const room = w - 10 - 280; // the graph keeps at least 280px
    if (l + r > room) { const k = room / (l + r); l = Math.max(150, Math.round(l * k)); r = Math.max(160, Math.round(r * k)); }
    return [l, r];
  };
  const left = $derived(fitPanels(winW)[0]);
  const right = $derived(fitPanels(winW)[1]);

  async function loadCases() {
    cases = await api.casesList();
    root = await api.casesRoot();
  }

  async function open(slug: string) {
    try {
      if (app.caseInfo && app.caseInfo.slug !== slug) { app.preview = null; app.queue = []; } // reviews belong to their case
      let info: CaseInfo | null = null;
      try {
        info = await api.caseOpen(slug);
      } catch (e) {
        if (errText(e) !== "PASSPHRASE") throw e;
        // A locked case: ask until it opens or the user gives up.
        let error = "";
        while (!info) {
          const pass = await askPass({ title: `Open ${slug}`, message: "This case is locked.", error });
          if (pass === null) return;
          toast("Opening…");
          try {
            info = await api.caseOpen(slug, pass);
          } catch (x) {
            error = errText(x);
          }
        }
      }
      app.caseInfo = info;
      if (info.note) toast(info.note);
      app.selection = [];
      localStorage.setItem("last-case", slug);
      showCases = false;
      await reload();
    } catch (e) {
      toast(errText(e), true);
    }
  }

  async function create() {
    try {
      app.caseInfo = await api.caseCreate(newTitle);
      localStorage.setItem("last-case", app.caseInfo.slug);
      newTitle = "";
      app.selection = [];
      showCases = false;
      await reload();
      await loadCases();
    } catch (e) {
      toast(errText(e), true);
    }
  }

  /** Show a review now, or queue it behind the one that is open. */
  function review(b: Batch) {
    if (app.preview || app.ask) app.queue.push(b);
    else app.preview = b;
  }
  $effect(() => {
    if (!app.preview && !app.ask && app.queue.length) app.preview = app.queue.shift()!;
  });

  /** Files dropped into imports/ (by `mnemo push` or by hand) come in one at a time. */
  let polling = false;
  async function pollInbox() {
    if (!app.caseInfo || polling) return;
    polling = true;
    try {
      for (let i = 0; i < 20; i++) {
        const item = await api.inboxTake();
        if (!item) break;
        app.leadsTick++;
        if (item.photo) await reload();
        if (item.error) toast(`imports/${item.file}: ${item.error} (moved to imports/failed/)`, true);
        else if (item.batch && batchUseful(item.batch)) review(item.batch);
        else toast(`imports/${item.file}: nothing new`);
      }
    } catch {
      /* the case may have closed meanwhile */
    } finally {
      polling = false;
    }
  }

  function drag(side: "left" | "right", ev: PointerEvent) {
    const start = ev.clientX;
    const w0 = side === "left" ? left : right;
    const move = (e: PointerEvent) => {
      const d = e.clientX - start;
      const w = Math.min(700, Math.max(150, side === "left" ? w0 + d : w0 - d));
      if (side === "left") leftPref = w; else rightPref = w;
    };
    const up = () => {
      window.removeEventListener("pointermove", move);
      window.removeEventListener("pointerup", up);
      localStorage.setItem("w-left", String(leftPref || left));
      localStorage.setItem("w-right", String(rightPref || right));
      window.dispatchEvent(new Event("resize"));
    };
    window.addEventListener("pointermove", move);
    window.addEventListener("pointerup", up);
  }

  const isTyping = (t: EventTarget | null) =>
    t instanceof HTMLElement && (t.isContentEditable || ["INPUT", "TEXTAREA", "SELECT"].includes(t.tagName));

  /** Ctrl+V outside a text field: an image becomes a photo, text becomes a note.
   *  Read in Rust, because WebKitGTK fires no paste event when nothing editable has focus. */
  async function onKeyPaste(ev: KeyboardEvent) {
    if (app.ask) {
      if (ev.key === "Escape") { ev.preventDefault(); app.ask.resolve(false); }
      else if (ev.key === "Enter") { ev.preventDefault(); app.ask.resolve(true); }
      return;
    }
    if (app.caseInfo && ev.ctrlKey && !ev.shiftKey && !ev.altKey && ev.key.toLowerCase() === "j") {
      ev.preventDefault();
      app.dock.open = !app.dock.open;
      return;
    }
    if (!app.caseInfo || isTyping(ev.target) || app.preview) return;
    const k = ev.key.toLowerCase();
    if ((ev.ctrlKey || ev.metaKey) && !ev.altKey && (k === "z" || (k === "y" && !ev.shiftKey))) {
      ev.preventDefault();
      undoRedo(k === "y" || ev.shiftKey);
      return;
    }
    if (!(ev.ctrlKey || ev.metaKey) || ev.altKey || k !== "v") return;
    ev.preventDefault();
    const c = await act(() => api.clipboardPaste());
    if (c) toast(c.kind === "photo" ? "Photo added" : "Note added from clipboard");
  }

  onMount(() => {
    loadCases().then(async () => {
      const last = (await api.caseInitial()) || localStorage.getItem("last-case");
      if (last && cases.some((c) => c.slug === last)) open(last);
    });
    const tick = () => (clock = new Date().toISOString().slice(0, 16).replace("T", " ") + " UTC");
    tick();
    const t = setInterval(tick, 10_000);
    window.addEventListener("keydown", onKeyPaste);
    app.dock.height = Number(localStorage.getItem("dock-h")) || 260;
    const unsub: Promise<() => void>[] = [
      listen<{ id: number; line: string; err: boolean }>("run-output", (ev) => {
        const r = app.runs.find((r) => r.id === ev.payload.id);
        if (!r) return;
        r.lines.push({ text: ev.payload.line, err: ev.payload.err });
        if (r.lines.length > 5000) r.lines.splice(0, r.lines.length - 5000);
      }),
      listen<{ state: string; url: string }>("capture-state", (ev) => {
        const c = app.capture;
        if (!c) return;
        if (ev.payload.state === "closed") { if (c.state !== "saving") app.capture = null; return; }
        if (c.state === "saving") return;
        c.state = ev.payload.state === "loaded" ? "loaded" : "loading";
        if (ev.payload.url) c.url = ev.payload.url;
      }),
      listen<RunDone>("run-done", (ev) => {
        const d = ev.payload;
        const r = app.runs.find((r) => r.id === d.id);
        if (!r) return;
        r.ended = Date.now();
        app.leadsTick++;
        r.batch = d.batch;
        r.error = d.error;
        r.state = d.cancelled ? "cancelled" : d.batch ? "done" : "failed";
        if (d.batch && !batchUseful(d.batch)) toast(`${d.tool}: nothing new found for ${d.value}`);
        else if (d.batch) review(d.batch);
        else if (!d.cancelled) toast(`${d.tool}: ${d.error ?? "failed"}`, true);
      }),
    ];
    const inboxTimer = setInterval(pollInbox, 2500);
    const onResize = () => (winW = window.innerWidth);
    window.addEventListener("resize", onResize);
    return () => {
      window.removeEventListener("resize", onResize);
      clearInterval(t);
      clearInterval(inboxTimer);
      window.removeEventListener("keydown", onKeyPaste);
      unsub.forEach((u) => u.then((f) => f()));
    };
  });
</script>

<div class="shell">
  <header>
    <About />
    {#if app.caseInfo}
      <button class="ghost case" onclick={() => { showCases = !showCases; loadCases(); }}>
        {app.caseInfo.title} ▾
      </button>
      <span class="muted">
        {app.graph.entities.length} nodes · {app.graph.links.length} links ·
        {app.graph.cards.filter((c) => c.kind === "photo").length} photos ·
        {app.graph.cards.filter((c) => c.kind === "note").length} notes
      </span>
    {/if}
    <span class="grow"></span>
    <span class="muted mono">{clock}</span>
  </header>

  {#if !app.caseInfo || showCases}
    <div class="cases">
      <div class="cases-box">
        <h3>Open a case</h3>
        {#each cases as c (c.slug)}
          <button class="case-row" onclick={() => open(c.slug)}>
            <span>{#if c.locked}<span class="lockmark" title="Locked: asks the passphrase">🔒</span>{/if}{c.title}</span><span class="muted mono">{c.locked ? "locked" : c.slug}</span>
          </button>
        {:else}
          <p class="muted">No cases yet.</p>
        {/each}
        <h3>New case</h3>
        <form class="row" onsubmit={(e) => { e.preventDefault(); create(); }}>
          <input class="grow" placeholder="CASE-03 phishing cluster" bind:value={newTitle} />
          <button class="primary" type="submit">Create case</button>
        </form>
        <p class="muted">Cases are saved in <span class="mono">{root}</span></p>
        {#if app.caseInfo}<button class="ghost" onclick={() => (showCases = false)}>Close</button>{/if}
      </div>
    </div>
  {:else}
    <main style="grid-template-columns: {left}px 5px minmax(0, 1fr) 5px {right}px">
      <section class="panel"><LeftPanel /></section>
      <div class="split" role="separator" aria-orientation="vertical" onpointerdown={(e) => drag("left", e)}></div>
      <section class="center">
        <div class="graph"><Graph />{#if app.view === "map"}{#await import("./lib/MapView.svelte") then m}<m.default />{/await}{/if}<CaptureBar /></div>
        <Dock />
      </section>
      <div class="split" role="separator" aria-orientation="vertical" onpointerdown={(e) => drag("right", e)}></div>
      <section class="panel"><RightPanel /></section>
    </main>
  {/if}

  {#if app.toast}
    <div class="toast" class:error={app.toastError}>{app.toast}</div>
  {/if}
  {#if app.viewerCard !== null}<Viewer />{/if}
  {#if app.preview}{#key app.preview}<ImportPreview />{/key}{/if}
  {#if app.ask}
    <div class="ask-back" role="presentation" onclick={() => app.ask?.resolve(false)}>
      <div class="ask" role="alertdialog" aria-label="Confirm" tabindex="-1" onclick={(e) => e.stopPropagation()} onkeydown={() => {}}>
        <p class="ask-text">{app.ask.message}</p>
        <div class="row" style="justify-content:flex-end">
          <button onclick={() => app.ask?.resolve(false)}>Cancel</button>
          <button class="primary danger-fill" onclick={() => app.ask?.resolve(true)}>{app.ask.ok}</button>
        </div>
      </div>
    </div>
  {/if}
  {#if app.pass}<PassDialog />{/if}
  {#if app.keysOpen}<KeysDialog />{/if}
  {#if app.extOpen}<ExtensionDialog />{/if}
  {#if app.pickBrowser}<BrowserPick />{/if}
  {#if app.dragCard}
    <div class="drag-ghost" style="left:{app.dragCard.x + 12}px; top:{app.dragCard.y + 12}px">{app.dragCard.label}</div>
  {/if}
</div>

<style>
  .ask-text { white-space: pre-wrap; overflow-wrap: anywhere; max-width: 560px; }
  .shell { display: flex; flex-direction: column; height: 100%; }
  header {
    display: flex; white-space: nowrap; overflow: hidden; align-items: center; gap: 12px; height: 36px; padding: 0 12px;
    border-bottom: 1px solid var(--line); flex: none;
  }
  .brand { letter-spacing: 0.02em; }
  .case { font-weight: 600; }
  main { flex: 1; display: grid; min-height: 0; min-width: 0; }
  .panel { background: var(--panel); overflow: auto; min-width: 0; }
  .center { display: flex; flex-direction: column; min-width: 0; min-height: 0; }
  .graph { position: relative; flex: 1; min-width: 0; min-height: 0; }
  .split { cursor: col-resize; background: var(--line); }
  .split:hover { background: var(--line-strong); }
  .cases { flex: 1; display: flex; justify-content: center; align-items: flex-start; padding-top: 10vh; }
  .cases-box { width: 520px; }
  .lockmark { margin-right: 6px; }
  .case-row {
    display: flex; justify-content: space-between; width: 100%; margin-bottom: 4px;
    padding: 8px 10px; text-align: left;
  }
  .toast {
    position: fixed; bottom: 16px; left: 50%; transform: translateX(-50%); background: #111;
    color: #fff; padding: 7px 14px; border-radius: 4px; z-index: 50; max-width: 70vw;
  }
  .toast.error { background: var(--danger); }
  .ask-back { position: fixed; inset: 0; z-index: 150; background: rgba(0, 0, 0, 0.35); display: grid; place-items: center; }
  .ask { background: #fff; border-radius: 6px; padding: 16px; width: min(420px, 90vw); border: 1px solid var(--line-strong); }
  .ask p { margin: 0 0 14px; line-height: 1.5; }
  .danger-fill { background: var(--danger); border-color: var(--danger); }
  .drag-ghost {
    position: fixed; z-index: 200; pointer-events: none; background: var(--note); border: 1px solid #d4c56a;
    padding: 4px 8px; border-radius: 4px; max-width: 200px; font-size: 12px; white-space: nowrap;
    overflow: hidden; text-overflow: ellipsis;
  }
</style>
