<script lang="ts">
  import { api, errText, typeColor, ENTITY_TYPES, type Batch, type CandEntity } from "./api";
  import { app, act, toast, entityById, nameOf, plural } from "./state.svelte";

  const batch = app.preview as Batch;
  // Editable copies: tick and type per row.
  let rows = $state(batch.entities.map((e) => ({ ...e, on: true })));

  // Text from the terminal has no root node: offer to link it to the selected node.
  const target = (() => {
    const s = app.selection.length === 1 && app.selection[0].kind === "entity" ? entityById(app.selection[0].id) : undefined;
    if (!s || batch.entities.some((e) => e.existing_id === s.id)) return undefined;
    return s;
  })();
  let linkTarget = $state(!!target);
  let linkLabel = $state("related to");

  const on = $derived(new Set(rows.filter((r) => r.on).map((r) => r.key)));
  const links = $derived(batch.links.filter((l) => on.has(l.src) && on.has(l.dst)));
  const fresh = $derived(rows.filter((r) => r.on && r.existing_id === null).length);
  const sorted = $derived([...rows].sort((a, b) => a.type.localeCompare(b.type) || a.value.localeCompare(b.value)));

  const allOn = $derived(rows.every((r) => r.on));
  function toggleAll() {
    const v = !allOn;
    for (const r of rows) r.on = v;
  }
  function onlyType(t: string) {
    for (const r of rows) r.on = r.type === t;
  }
  const types = $derived([...new Set(rows.map((r) => r.type))].sort());

  const attrText = (e: CandEntity) => Object.entries(e.attrs).map(([k, v]) => `${k}: ${v}`).join(" · ");

  async function apply() {
    const keep = rows.filter((r) => r.on);
    if (!keep.length) return toast("Nothing ticked", true);
    const out: Batch = {
      ...batch,
      entities: keep.map(({ on: _on, ...e }) => e),
      links: [...links],
    };
    if (target && linkTarget) {
      const tk = `${target.type}|${target.value}`;
      out.entities.push({ key: tk, type: target.type, value: target.value, label: "", attrs: {}, existing_id: target.id });
      for (const r of keep) out.links.push({ src: tk, dst: r.key, type: "Relationship", label: linkLabel, datetime_utc: "" });
    }
    try {
      const res = await act(() => api.importApply(out));
      if (!res) return;
      toast(`Added ${plural(res.added, "node")}, updated ${res.updated}, ${plural(res.links, "new link")}`);
      app.preview = null;
    } catch (e) {
      toast(errText(e), true);
    }
  }

  function onKey(ev: KeyboardEvent) {
    if (ev.key === "Escape") { ev.preventDefault(); app.preview = null; }
    else if (ev.key === "Enter" && (ev.ctrlKey || ev.metaKey)) { ev.preventDefault(); apply(); }
  }
</script>

<svelte:window onkeydown={onKey} />

<div class="back" role="presentation" onclick={() => (app.preview = null)}>
  <div class="box" role="dialog" aria-label="Review results" tabindex="-1" onclick={(e) => e.stopPropagation()} onkeydown={() => {}}>
    <div class="row top">
      <h2>Review before adding: <span class="tool">{batch.tool}</span></h2>
      <span class="grow"></span>
      <button class="ghost" onclick={() => (app.preview = null)} title="Esc">✕</button>
    </div>
    {#if batch.detail}<div class="mono muted detail" title={batch.detail}>{batch.detail}</div>{/if}
    {#each batch.notes as n}<div class="muted small">{n}</div>{/each}

    <div class="row filters">
      <button onclick={toggleAll}>{allOn ? "Untick all" : "Tick all"}</button>
      <span class="muted small">Only:</span>
      {#each types as t}<button class="chip" style="border-color:{typeColor(t)}" onclick={() => onlyType(t)}>{t}</button>{/each}
    </div>

    <div class="table">
      {#each sorted as r (r.key)}
        <label class="r" class:off={!r.on}>
          <input type="checkbox" bind:checked={r.on} />
          <select bind:value={r.type} style="border-left:3px solid {typeColor(r.type)}">
            {#each ENTITY_TYPES as t}<option>{t}</option>{/each}
          </select>
          <span class="val">
            <span class="mono">{r.value}</span>
            {#if r.label}<span class="muted"> · {r.label}</span>{/if}
            {#if Object.keys(r.attrs).length}<span class="attrs muted">{attrText(r)}</span>{/if}
          </span>
          {#if r.existing_id !== null}<span class="tag on-graph" title="Already on the graph: new fields are added to it">on graph</span>
          {:else}<span class="tag new">new</span>{/if}
        </label>
      {/each}
    </div>

    {#if target}
      <label class="linkto">
        <input type="checkbox" bind:checked={linkTarget} />
        <span>Link every ticked node to <strong>{nameOf(target.id)}</strong> as</span>
        <input bind:value={linkLabel} disabled={!linkTarget} />
      </label>
    {/if}

    <div class="row foot">
      <span class="muted">{plural(on.size, "node")} ticked ({fresh} new) · {plural(links.length + (target && linkTarget ? on.size : 0), "link")}</span>
      <span class="grow"></span>
      <button onclick={() => (app.preview = null)}>Cancel</button>
      <button class="primary" onclick={apply} disabled={!on.size}>Add to graph</button>
    </div>
  </div>
</div>

<style>
  .back { position: fixed; inset: 0; z-index: 140; background: rgba(0, 0, 0, 0.35); display: grid; place-items: center; }
  .box { background: #fff; border: 1px solid var(--line-strong); border-radius: 6px; width: min(860px, 94vw); max-height: 86vh; display: flex; flex-direction: column; padding: 14px 16px; gap: 6px; }
  h2 { font-size: 15px; margin: 0; }
  .tool { font-family: ui-monospace, monospace; }
  .detail { font-size: 12px; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .small { font-size: 12px; }
  .filters { flex-wrap: wrap; gap: 4px; margin-top: 4px; }
  .chip { border-left-width: 3px; padding: 1px 8px; font-size: 12px; }
  .table { overflow: auto; border: 1px solid var(--line); border-radius: 4px; min-height: 120px; }
  .r { display: grid; grid-template-columns: 22px 130px 1fr auto; gap: 8px; align-items: center; padding: 4px 8px; border-bottom: 1px solid var(--line); cursor: pointer; }
  .r.off { opacity: 0.45; }
  .r select { padding: 2px 4px; font-size: 12px; }
  .val { min-width: 0; overflow: hidden; }
  .val .mono { word-break: break-all; }
  .attrs { display: block; font-size: 11px; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  .tag { font-size: 11px; padding: 1px 6px; border-radius: 10px; border: 1px solid var(--line-strong); }
  .tag.new { background: #dafbe1; border-color: #4ac26b; }
  .linkto { display: grid; grid-template-columns: auto auto minmax(120px, 1fr); gap: 8px; align-items: center; margin: 4px 0 0; font-weight: normal; text-transform: none; letter-spacing: 0; color: inherit; font-size: 13px; }
  .linkto input[type="checkbox"] { width: auto; margin: 0; }
  .foot { margin-top: 6px; gap: 8px; }
</style>
