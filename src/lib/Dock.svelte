<script lang="ts">
  import { tick } from "svelte";
  import Terminal from "./Terminal.svelte";
  import Timeline from "./Timeline.svelte";
  import Leads from "./Leads.svelte";
  import { api, errText, batchUseful } from "./api";
  import { app, plural, toast, type Run } from "./state.svelte";

  let terms = $state<{ key: number; title: string }[]>([]);
  let nextKey = 1;
  const getters = new Map<number, () => { text: string; selected: boolean }>();
  let logBox = $state<HTMLDivElement>();

  export function newTerminal() {
    const key = nextKey++;
    terms.push({ key, title: `Terminal ${key}` });
    app.dock.open = true;
    app.dock.tab = `t${key}`;
  }

  function closeTerminal(key: number) {
    const i = terms.findIndex((t) => t.key === key);
    if (i < 0) return;
    terms.splice(i, 1);
    getters.delete(key);
    if (app.dock.tab === `t${key}`) app.dock.tab = terms.length ? `t${terms[Math.max(0, i - 1)].key}` : "runs";
  }

  function showTab(tab: string) {
    app.dock.tab = tab;
    app.dock.open = true;
  }

  $effect(() => {
    // Opening the dock on a terminal tab with no terminal yet starts one.
    if (app.dock.open && app.dock.tab === "term" && !terms.length) newTerminal();
    else if (app.dock.tab === "term" && terms.length) app.dock.tab = `t${terms[terms.length - 1].key}`;
  });

  const run = $derived(app.runs.find((r) => r.id === app.dock.run) ?? app.runs[app.runs.length - 1]);
  $effect(() => {
    void run?.lines.length;
    tick().then(() => { if (logBox && logBox.scrollHeight - logBox.scrollTop - logBox.clientHeight < 80) logBox.scrollTop = logBox.scrollHeight; });
  });

  async function sendToGraph() {
    const key = Number(app.dock.tab.slice(1));
    const get = getters.get(key);
    if (!get) return;
    const { text, selected } = get();
    if (!text.trim()) return toast("Nothing to send: the terminal is empty", true);
    try {
      const firstCmd = text.split("\n").find((l) => /[$#❯>] \S/.test(l))?.replace(/^.*?[$#❯>] /, "") ?? "";
      const detail = (selected ? "terminal selection" : "terminal output") + (firstCmd ? `: ${firstCmd}` : "");
      const b = await api.textExtract(text, "terminal", detail.slice(0, 200));
      if (!b.entities.length) return toast("No domains, IPs, emails, URLs or hashes found in " + (selected ? "the selection" : "the recent output"), true);
      app.preview = b;
    } catch (e) {
      toast(errText(e), true);
    }
  }

  function elapsed(r: Run) {
    const s = Math.round(((r.ended ?? Date.now()) - r.started) / 1000);
    return s < 60 ? `${s}s` : `${Math.floor(s / 60)}m ${s % 60}s`;
  }
  let now = $state(Date.now());
  $effect(() => {
    if (!app.runs.some((r) => r.state === "running")) return;
    const t = setInterval(() => (now = Date.now()), 1000);
    return () => clearInterval(t);
  });

  function resizeStart(ev: PointerEvent) {
    const y0 = ev.clientY, h0 = app.dock.height;
    const move = (e: PointerEvent) => (app.dock.height = Math.max(120, Math.min(window.innerHeight - 220, h0 - (e.clientY - y0))));
    const up = () => {
      window.removeEventListener("pointermove", move);
      window.removeEventListener("pointerup", up);
      localStorage.setItem("dock-h", String(app.dock.height));
    };
    window.addEventListener("pointermove", move);
    window.addEventListener("pointerup", up);
  }
  const running = $derived(app.runs.filter((r) => r.state === "running").length);
  const onTerm = $derived(terms.some((t) => app.dock.tab === `t${t.key}`));
</script>

<div class="dock" style="height:{app.dock.open ? app.dock.height : 32}px">
  {#if app.dock.open}<div class="grip" role="separator" aria-orientation="horizontal" onpointerdown={resizeStart}></div>{/if}
  <div class="bar">
    <button class="tab" class:cur={app.dock.open && app.dock.tab === "runs"} onclick={() => showTab("runs")}>
      Tool runs{#if running}<span class="dot" title="{running} running"></span>{/if}
    </button>
    <button class="tab" class:cur={app.dock.open && app.dock.tab === "time"} onclick={() => showTab("time")}>Timeline</button>
    <button class="tab" class:cur={app.dock.open && app.dock.tab === "leads"} onclick={() => showTab("leads")} title="What the case has not done yet, and pages to visit">Leads</button>
    {#each terms as t (t.key)}
      <span class="tab" class:cur={app.dock.open && app.dock.tab === `t${t.key}`}>
        <button class="ghost" onclick={() => showTab(`t${t.key}`)}>{t.title}</button>
        <button class="ghost x" title="Close terminal" onclick={() => closeTerminal(t.key)}>×</button>
      </span>
    {/each}
    <button class="ghost" title="New terminal (in the case folder)" onclick={newTerminal}>+ Terminal</button>
    <span class="grow"></span>
    {#if app.dock.open && onTerm}
      <button class="primary" onclick={sendToGraph} title="Find nodes in the selection (or the recent output) and review them">Send to graph</button>
    {/if}
    <button class="ghost" title="Show or hide (Ctrl+J)" onclick={() => (app.dock.open = !app.dock.open)}>{app.dock.open ? "▾" : "▴"}</button>
  </div>

  <div class="body" class:gone={!app.dock.open}>
    {#each terms as t (t.key)}
      <Terminal active={app.dock.open && app.dock.tab === `t${t.key}`} onexit={() => closeTerminal(t.key)} register={(g) => getters.set(t.key, g)} />
    {/each}
    {#if app.dock.tab === "time"}<Timeline />{/if}
    {#if app.dock.tab === "leads"}<Leads />{/if}
    {#if app.dock.tab === "runs"}
      <div class="runs">
        <div class="list">
          {#each [...app.runs].reverse() as r (r.id)}
            <button class="run" class:cur={run?.id === r.id} onclick={() => (app.dock.run = r.id)}>
              <span class="st {r.state}">{r.state === "running" ? "●" : r.state === "done" ? "✓" : r.state === "cancelled" ? "–" : "!"}</span>
              <span class="grow ell"><strong>{r.tool}</strong> {r.value}</span>
              <span class="muted mono">{(void now, elapsed(r))}</span>
            </button>
          {:else}
            <p class="muted pad">Select a node and pick a tool under <em>Run a tool</em> in the left panel. Output shows here, then you review what goes on the graph.</p>
          {/each}
        </div>
        {#if run}
          <div class="log">
            <div class="row head">
              <span class="mono ell grow" title={run.dir}>$ {run.command}</span>
              {#if run.state === "running"}
                <button class="danger" onclick={() => api.runCancel(run.id)}>Cancel</button>
              {:else if run.batch && !batchUseful(run.batch)}
                <span class="muted">Nothing new found</span>
              {:else if run.batch}
                <button class="primary" onclick={() => (app.preview = run.batch)}>Review {plural(run.batch.entities.length, "node")}</button>
              {/if}
            </div>
            <div class="out mono" bind:this={logBox}>
              {#each run.lines as l, i (i)}<div class:err={l.err}>{l.text || " "}</div>{/each}
              {#if run.error}<div class="err strong">{run.error}</div>{/if}
              {#if run.state !== "running"}<div class="muted">Saved in {run.dir}</div>{/if}
            </div>
          </div>
        {/if}
      </div>
    {/if}
  </div>
</div>

<style>
  .dock { position: relative; display: flex; flex-direction: column; border-top: 1px solid var(--line-strong); background: #fff; flex: none; }
  .grip { position: absolute; top: -4px; left: 0; right: 0; height: 7px; cursor: row-resize; z-index: 5; }
  .bar { display: flex; align-items: center; gap: 4px; height: 31px; padding: 0 6px; border-bottom: 1px solid var(--line); background: var(--panel); flex: none; white-space: nowrap; overflow: hidden; }
  .bar button { padding: 2px 8px; }
  .tab { display: inline-flex; align-items: center; border: 1px solid transparent; border-radius: 4px; background: none; padding: 0; }
  button.tab { padding: 2px 8px; }
  .tab.cur { background: #fff; border-color: var(--line-strong); font-weight: 600; }
  .tab .x { padding: 0 6px; color: var(--muted); }
  .dot { display: inline-block; width: 7px; height: 7px; border-radius: 50%; background: #2da44e; margin-left: 6px; animation: pulse 1s infinite alternate; }
  @keyframes pulse { to { opacity: .3; } }
  .hint { font-size: 12px; }
  .body { position: relative; flex: 1; min-height: 0; }
  .gone { display: none; }
  .runs { position: absolute; inset: 0; display: grid; grid-template-columns: minmax(160px, 30%) 1fr; }
  .list { border-right: 1px solid var(--line); overflow: auto; }
  .run { display: flex; gap: 6px; align-items: center; width: 100%; border: 0; border-bottom: 1px solid var(--line); border-radius: 0; text-align: left; padding: 6px 8px; background: none; }
  .run.cur { background: var(--sel, #eef4ff); }
  .st.running { color: #2da44e; } .st.failed { color: var(--danger); } .st.done { color: #2da44e; }
  .ell { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .pad { padding: 10px; }
  .log { display: flex; flex-direction: column; min-width: 0; min-height: 0; }
  .head { padding: 4px 8px; border-bottom: 1px solid var(--line); gap: 8px; }
  .out { flex: 1; overflow: auto; padding: 6px 8px; font-size: 12px; line-height: 1.45; white-space: pre-wrap; word-break: break-all; }
  .err { color: #9a6700; }
  .strong { color: var(--danger); font-weight: 600; }
</style>
