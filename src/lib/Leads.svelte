<script lang="ts">
  // Bottom dock, "Leads" tab: what the case has not done yet (left) and the pages to look at by hand (right).
  import { api, errText, type ToolInfo } from "./api";
  import { app, act, ask, toast, openLink, runToolOn, entityById, nameOf, plural } from "./state.svelte";
  import { findLeads, sortLeads, type Lead, type RunRec, type Visit } from "./leads";

  let runs = $state<RunRec[]>([]);
  let visits = $state<Visit[]>([]);
  let ignored = $state<string[]>([]);
  let tools = $state<ToolInfo[]>([]);
  let showAside = $state(false);
  let showDone = $state(false);
  let newUrl = $state("");

  async function load() {
    if (!app.caseInfo) return;
    try {
      [runs, visits, ignored, tools] = await Promise.all([api.runsDone(), api.visits(), api.leadsIgnored(), api.tools()]);
    } catch (e) {
      toast(errText(e), true);
    }
  }
  // Again whenever the board changes, a run ends or a page comes in from the extension.
  $effect(() => {
    void app.graph;
    void app.leadsTick;
    void app.caseInfo?.slug;
    load();
  });

  const all = $derived(sortLeads(findLeads(app.graph, runs, visits)));
  const open = $derived(all.filter((l) => !ignored.includes(l.id)));
  const aside = $derived(all.filter((l) => ignored.includes(l.id)));
  const todo = $derived(visits.filter((v) => v.state === "todo"));
  const shownVisits = $derived(showDone ? visits : todo);

  const toolOf = (id: string) => tools.find((t) => t.id === id);
  const ready = (l: Lead) => (l.action.kind === "tool" ? l.action.tools.map(toolOf).filter((t): t is ToolInfo => !!t?.available).slice(0, 2) : []);
  const missing = (l: Lead) => (l.action.kind === "tool" ? l.action.tools.map((id) => toolOf(id)?.name ?? id.replace(/^x:/, "")).slice(0, 2).join(" or ") : "");

  function show(l: Lead) {
    if (l.nodes.length === 1) {
      app.selection = [{ kind: "entity", id: l.nodes[0] }];
      app.highlight = null;
      window.dispatchEvent(new CustomEvent("mnemo-focus", { detail: l.nodes[0] }));
    } else {
      app.highlight = { nodes: l.nodes, links: [], kind: "group", label: l.title };
    }
  }

  async function aside_(l: Lead, on: boolean) {
    await act(() => api.leadsIgnore(l.id, on));
    await load();
  }

  async function run(l: Lead, t: ToolInfo) {
    const e = l.action.kind === "tool" ? entityById(l.action.node) : undefined;
    if (e) await runToolOn(t, e);
  }

  async function doAction(l: Lead) {
    const a = l.action;
    if (a.kind === "visit") {
      try {
        for (const p of a.pages) await api.visitAdd([p.url], p.node, "never opened");
        toast(`${plural(a.pages.length, "page")} on the visit list`);
      } catch (e) {
        toast(errText(e), true);
      }
      await load();
    } else if (a.kind === "add") {
      await api.groupBegin(`Add ${a.type} ${a.value}`);
      const made = await act(async () => {
        try {
          const n = await api.entityUpsert({ type: a.type, value: a.value });
          await api.linkUpsert({ src: a.from, dst: n.id, type: "Correlation", label: a.label, confidence: "low" });
          return n;
        } finally {
          await api.groupEnd();
        }
      }, `Added ${a.type} ${a.value}`);
      if (made) {
        app.selection = [{ kind: "entity", id: made.id }];
        window.dispatchEvent(new CustomEvent("mnemo-focus", { detail: made.id }));
      }
    } else if (a.kind === "link") {
      const names = a.nodes.map(nameOf).join("\n");
      if (!(await ask(`Link these as "${a.label}" (low confidence)?\n\n${names}\n\nOnly if you looked and they match.`, "Link"))) return;
      await api.groupBegin(`Link ${a.nodes.length} as ${a.label}`);
      await act(async () => {
        try {
          for (let i = 1; i < a.nodes.length; i++) await api.linkUpsert({ src: a.nodes[0], dst: a.nodes[i], type: "Similarity", label: a.label, confidence: "low" });
        } finally {
          await api.groupEnd();
        }
      }, `Linked ${plural(a.nodes.length, "profile")} as ${a.label}`);
    } else {
      show(l);
    }
  }

  const actionText = (l: Lead) =>
    l.action.kind === "visit" ? `Add ${l.action.pages.length} to the visit list`
    : l.action.kind === "add" ? `Add ${l.action.type} ${l.action.value}`
    : l.action.kind === "link" ? "Link them…"
    : "";

  // ---- visit list ----
  async function addUrl() {
    const u = newUrl.trim();
    if (!u) return;
    const url = /^https?:\/\//i.test(u) ? u : `https://${u}`;
    const sel = app.selection.find((s) => s.kind === "entity");
    try {
      await api.visitAdd([url], sel?.id ?? null, "");
      newUrl = "";
    } catch (e) {
      toast(errText(e), true);
    }
    await load();
  }
  async function setState(v: Visit, state: Visit["state"]) {
    try {
      await api.visitSet(v.id, state);
    } catch (e) {
      toast(errText(e), true);
    }
    await load();
  }
  async function remove(v: Visit) {
    try {
      await api.visitDelete(v.id);
    } catch (e) {
      toast(errText(e), true);
    }
    await load();
  }
  function pick(v: Visit) {
    if (v.entity_id && entityById(v.entity_id)) {
      app.selection = [{ kind: "entity", id: v.entity_id }];
      window.dispatchEvent(new CustomEvent("mnemo-focus", { detail: v.entity_id }));
    }
  }
</script>

<div class="leads">
  <section class="col">
    <div class="head row">
      <strong>Leads</strong>
      <span class="muted">{open.length ? plural(open.length, "thing") + " not done yet" : ""}</span>
      <span class="grow"></span>
      {#if aside.length}<button class="ghost small" onclick={() => (showAside = !showAside)}>{showAside ? "Hide" : "Show"} {aside.length} put aside</button>{/if}
    </div>
    <div class="scroll">
      {#each open as l (l.id)}
        {@render item(l, false)}
      {:else}
        <p class="muted pad">{app.graph.entities.length ? "Nothing obvious left. Rules look for usernames not searched, emails not checked, the same avatar or name on two profiles, handles inside emails, profiles never opened and nodes on their own." : "Add a node to the case first."}</p>
      {/each}
      {#if showAside}
        {#each aside as l (l.id)}{@render item(l, true)}{/each}
      {/if}
    </div>
  </section>

  <section class="col">
    <div class="head row">
      <strong>Visit list</strong>
      <span class="muted">{todo.length ? `${todo.length} to go` : ""}</span>
      <span class="grow"></span>
      <label class="check small"><input type="checkbox" bind:checked={showDone} /> done too</label>
      {#if todo.length}<button class="primary" title="Opens in the browser you picked" onclick={() => openLink(todo[0].url)}>Open next</button>{/if}
    </div>
    <form class="row add" onsubmit={(e) => { e.preventDefault(); addUrl(); }}>
      <input bind:value={newUrl} placeholder="Add a page: https://…" />
      <button type="submit">Add</button>
    </form>
    <div class="scroll">
      {#each shownVisits as v (v.id)}
        <div class="visit" class:done={v.state !== "todo"}>
          <span class="st" title={v.state}>{v.state === "done" ? "✓" : v.state === "skipped" ? "–" : "○"}</span>
          <div class="grow min">
            <button class="ghost text ell url" title={`${v.url}\nOpens in the browser you picked`} onclick={() => openLink(v.url)}>{v.url.replace(/^https?:\/\//, "")}</button>
            <div class="muted small ell">
              {#if v.entity_id && entityById(v.entity_id)}<button class="ghost text small" onclick={() => pick(v)}>{nameOf(v.entity_id)}</button>{/if}
              {v.reason}{v.state !== "todo" && v.done_utc ? ` · ${v.state} ${v.done_utc.slice(0, 16).replace("T", " ")}` : ""}
            </div>
          </div>
          {#if v.state === "todo"}
            <button class="small" title="Looked at it" onclick={() => setState(v, "done")}>Done</button>
            <button class="ghost small" onclick={() => setState(v, "skipped")}>Skip</button>
          {:else}
            <button class="ghost small" onclick={() => setState(v, "todo")}>Again</button>
          {/if}
          <button class="ghost small x" title="Remove from the list" onclick={() => remove(v)}>×</button>
        </div>
      {:else}
        <p class="muted pad">Pages to look at yourself. Open one, read it with the browser extension (Alt+Shift+M) and send it: it is ticked off here. Nothing is opened by itself.</p>
      {/each}
    </div>
  </section>
</div>

{#snippet item(l: Lead, isAside: boolean)}
  <div class="lead" class:aside={isAside}>
    <div class="grow min">
      <div><span class="tag">{l.rule}</span> <button class="ghost text title" onclick={() => show(l)} title="Show on the graph">{l.title}</button></div>
      <div class="muted small">{l.why}</div>
      <div class="acts row">
        {#if l.action.kind === "tool"}
          {#each ready(l) as t (t.id)}
            <button class="small" title={t.about} onclick={() => run(l, t)}>Run {t.name}</button>
          {:else}
            <span class="muted small">{missing(l)} is not installed (see + More tools).</span>
          {/each}
        {:else if actionText(l)}
          <button class="small" onclick={() => doAction(l)}>{actionText(l)}</button>
        {/if}
        <button class="ghost small" onclick={() => show(l)}>Show</button>
        <span class="grow"></span>
        {#if isAside}
          <button class="ghost small" onclick={() => aside_(l, false)}>Bring back</button>
        {:else}
          <button class="ghost small muted" title="Not useful here: hide it for this case" onclick={() => aside_(l, true)}>Put aside</button>
        {/if}
      </div>
    </div>
  </div>
{/snippet}

<style>
  .leads { position: absolute; inset: 0; display: grid; grid-template-columns: 1fr 1fr; }
  .col { display: flex; flex-direction: column; min-width: 0; min-height: 0; }
  .col + .col { border-left: 1px solid var(--line); }
  .head { gap: 8px; padding: 4px 8px; border-bottom: 1px solid var(--line); min-height: 30px; }
  .row { display: flex; align-items: center; gap: 6px; }
  .grow { flex: 1; }
  .min { min-width: 0; }
  .scroll { flex: 1; overflow: auto; }
  .pad { padding: 10px; }
  .small { font-size: 12px; }
  .lead { display: flex; padding: 6px 8px; border-bottom: 1px solid var(--line); }
  .lead.aside { opacity: .6; }
  .tag { font-size: 11px; border: 1px solid var(--line-strong); border-radius: 3px; padding: 0 4px; color: var(--muted); white-space: nowrap; }
  .title { font-weight: 600; padding: 0; text-align: left; }
  .acts { margin-top: 4px; flex-wrap: wrap; }
  .acts button { padding: 1px 8px; }
  .add { padding: 4px 8px; border-bottom: 1px solid var(--line); }
  .add input { flex: 1; }
  .visit { display: flex; align-items: center; gap: 6px; padding: 4px 8px; border-bottom: 1px solid var(--line); }
  .visit.done { color: var(--muted); }
  .visit button { padding: 1px 8px; }
  .st { width: 14px; text-align: center; }
  .url { padding: 0; max-width: 100%; display: block; text-align: left; }
  .text { padding: 0 2px; }
  .ell { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .check { display: inline-flex; align-items: center; gap: 4px; margin: 0; color: var(--muted); white-space: nowrap; }
  .x { color: var(--muted); }
</style>
