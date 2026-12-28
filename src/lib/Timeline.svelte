<script lang="ts">
  // Dated links, fields, evidence (and optionally when nodes were added), oldest first.
  import { app } from "./state.svelte";
  import { visible, filterActive } from "./analysis";
  import { timeline, type EventKind, type TimeEvent } from "./timeline";

  const KINDS: { k: EventKind; name: string; about: string }[] = [
    { k: "link", name: "Links", about: "Links with a date" },
    { k: "field", name: "Fields", about: "Dates written in node fields, e.g. whois created" },
    { k: "evidence", name: "Evidence", about: "When photos and notes were captured" },
    { k: "added", name: "Added", about: "When each node was put on the board" },
  ];
  let on = $state<Record<EventKind, boolean>>(JSON.parse(localStorage.getItem("tl-kinds") ?? "null") ?? { link: true, field: true, evidence: true, added: false });
  $effect(() => localStorage.setItem("tl-kinds", JSON.stringify(on)));
  let q = $state("");
  let cur = $state<TimeEvent | null>(null);

  // The type and confidence filter applies; its date range is about when things were added.
  const shown = $derived(visible(app.graph, { ...app.filter, from: "", to: "" }));
  const all = $derived(timeline(shown, { added: on.added }));
  const events = $derived(all.filter((e) => on[e.kind] && (!q || e.text.toLowerCase().includes(q.toLowerCase()) || e.when.startsWith(q))));
  const span = $derived(events.length ? `${events[0].when.slice(0, 10)} – ${events[events.length - 1].when.slice(0, 10)}` : "");

  function show(e: TimeEvent) {
    cur = e;
    if (e.card != null && !e.entities.length) {
      app.selection = [{ kind: "card", id: e.card }];
      return;
    }
    app.selection = e.entities.map((id) => ({ kind: "entity" as const, id }));
    app.highlight = {
      nodes: e.entities,
      links: e.link != null ? [e.link] : [],
      label: `${e.when.replace("T", " ")} · ${e.text}`,
      kind: "path",
    };
  }
  const fmt = (w: string) => (w.length > 10 ? `${w.slice(0, 10)} ${w.slice(11, 16)}` : w);
</script>

<div class="tl">
  <div class="top">
    {#each KINDS as k (k.k)}
      <label title={k.about}><input type="checkbox" bind:checked={on[k.k]} /> {k.name}</label>
    {/each}
    <input class="q" placeholder="Search or 2015-02" bind:value={q} />
    <span class="muted count">{events.length} events{span ? ` · ${span}` : ""}{filterActive(app.filter) ? " · filtered" : ""}</span>
  </div>
  <div class="list">
    {#each events as e, i (i)}
      {#if i === 0 || events[i - 1].when.slice(0, 4) !== e.when.slice(0, 4)}
        <div class="year">{e.when.slice(0, 4)}</div>
      {/if}
      <button class="ev" class:cur={cur === e} onclick={() => show(e)}>
        <span class="mono when">{fmt(e.when)}</span>
        <span class="kind {e.kind}">{e.kind === "evidence" ? "evidence" : e.kind}</span>
        <span class="ell grow">{e.text}</span>
      </button>
    {:else}
      <p class="muted pad">
        Nothing dated yet. Give a link a date (select it, then <em>Date</em>), run whois for registration dates,
        or capture a page. Tick <em>Added</em> to see when each node was put on the board.
      </p>
    {/each}
  </div>
</div>

<style>
  .tl { position: absolute; inset: 0; display: flex; flex-direction: column; }
  .top { display: flex; flex-wrap: wrap; align-items: center; gap: 4px 10px; padding: 4px 8px; border-bottom: 1px solid var(--line); flex: none; }
  .top label { display: flex; gap: 4px; align-items: center; white-space: nowrap; }
  .top label input { width: auto; }
  .q { width: 160px; padding: 2px 6px; }
  .count { margin-left: auto; white-space: nowrap; font-size: 12px; }
  .list { flex: 1; overflow: auto; }
  .year { position: sticky; top: 0; background: var(--panel); font-weight: 600; font-size: 12px; padding: 2px 8px; border-bottom: 1px solid var(--line); }
  .ev { display: flex; gap: 10px; align-items: center; width: 100%; border: 0; border-bottom: 1px solid var(--line); border-radius: 0; background: none; text-align: left; padding: 4px 8px; }
  .ev:hover { background: #f6f8fa; }
  .ev.cur { background: var(--sel, #eef4ff); }
  .when { width: 120px; flex: none; font-size: 12px; }
  .kind { width: 64px; flex: none; font-size: 11px; color: var(--muted); }
  .kind.link { color: #1e5fd2; } .kind.field { color: #8250df; } .kind.evidence { color: #1e7d34; }
  .ell { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .pad { padding: 10px; }
</style>
