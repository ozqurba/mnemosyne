<script lang="ts">
  // Ready-made tool files. Adding one copies it to the tools folder; its button then shows
  // on nodes of the types it takes. The program itself is installed by the user.
  import { onMount } from "svelte";
  import { api, errText, type LibTool } from "./api";
  import { app, ask, toast } from "./state.svelte";

  let { onclose, onadded }: { onclose: () => void; onadded: () => void } = $props();

  let list = $state<LibTool[]>([]);
  let loaded = $state(false);
  let only = $state("");
  const types = $derived([...new Set(list.flatMap((t) => t.takes))].sort());
  const shown = $derived(list.filter((t) => !only || t.takes.includes(only)));

  const load = () =>
    api.library().then((l) => ((list = l), (loaded = true))).catch((e) => toast(errText(e), true));
  onMount(load);
  // Back from the keys page: show which keys are saved now.
  let wasOpen = false;
  $effect(() => {
    if (wasOpen && !app.keysOpen) load();
    wasOpen = app.keysOpen;
  });

  async function add(t: LibTool, replace = false) {
    if (replace && !(await ask(`Your ${t.file} differs from the library's. Replace it?\n\nYours is kept next to it as ${t.file}.old.`, "Replace"))) return;
    try {
      await api.libraryAdd(t.file, replace);
      if (t.keys.some(([, set]) => !set)) toast(`${t.name} added. It needs your ${t.keys.filter(([, s]) => !s).map(([k]) => k).join(", ")} key: Add key`);
      else toast(t.installed ? `${t.name} added: select a node (${t.takes.join(", ")}) to run it` : `${t.name} added. Install it to use it (see below its name)`);
      onadded();
      load();
    } catch (e) {
      toast(errText(e), true);
    }
  }
  const go = (url: string) => api.openUrl(url).catch((e) => toast(errText(e), true));
</script>

<svelte:window onkeydown={(e) => e.key === "Escape" && onclose()} />

<!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
<div class="back" onclick={(e) => e.target === e.currentTarget && onclose()}>
  <div class="box" role="dialog" aria-label="Tool library">
    <div class="row head">
      <h2>Tool library</h2>
      <span class="grow"></span>
      <label class="small">For
        <select bind:value={only}>
          <option value="">every node type</option>
          {#each types as k}<option value={k}>{k}</option>{/each}
        </select>
      </label>
      <button class="ghost" title="Close (Esc)" onclick={onclose}>×</button>
    </div>
    <p class="muted small">
      Each tool runs a program on your computer with the node's value, and puts what it finds on the board.
      Adding one shows its button under <em>Run a tool</em>; the program itself you install once.
      Each says who sees the value when it runs: think of OPSEC before running a tool on a case.
    </p>

    <div class="list">
      {#if !loaded}<p class="muted">Loading…</p>{/if}
      {#each shown as t (t.file)}
        <div class="tool">
          <div class="row top">
            <strong>{t.name}</strong>
            {#each t.takes as k}<span class="chip">{k}</span>{/each}
            <span class="grow"></span>
            {#if t.added === "same"}
              <span class="ok">Added</span>
            {:else if t.added === "edited"}
              <span class="muted small">Your file differs</span>
              <button onclick={() => add(t, true)}>Replace</button>
            {:else}
              <button class="primary" onclick={() => add(t)}>Add</button>
            {/if}
          </div>
          <div>{t.about}</div>
          {#if t.keys.length}
            <div class="small">
              <span class="keychip">Needs your key</span>
              {#each t.keys as [k, set]}<span class={set ? "ok" : "warn"}>{k}{set ? " ✓" : " (not set)"}</span>{" "}{/each}
              {#if t.keys.some(([, set]) => !set)}<button class="link" onclick={() => (app.keysOpen = true)}>Add key</button>{/if}
            </div>
          {/if}
          {#if t.sends}<div class="small"><span class="net">Who sees the value</span> {t.sends}</div>{/if}
          <div class="mono small cmd" title="What it runs; {'{value}'} is the node's value">{t.command}</div>
          <div class="small">
            {#if t.installed}
              <span class="ok">Installed</span>
            {:else if t.other_program}
              <span class="warn">A different program named {t.command.split(" ")[0]} is installed ({t.other_program}).</span> <span class="muted">{t.install}</span>
            {:else}
              <span class="warn">Not installed.</span> <span class="muted">{t.install}</span>
            {/if}
            {#if t.homepage}· <button class="link" onclick={() => go(t.homepage)}>{t.homepage.replace(/^https:\/\/(github\.com\/)?/, "")}</button>{/if}
          </div>
        </div>
      {/each}
    </div>

    <div class="row foot">
      <button onclick={() => api.toolsFolder().catch((e) => toast(errText(e), true))}>Open tools folder</button>
      <span class="muted small">Write your own: one small .toml file per tool, explained in README.txt there.</span>
    </div>
  </div>
</div>

<style>
  .back { position: fixed; inset: 0; z-index: 140; background: rgba(0, 0, 0, 0.35); display: grid; place-items: center; }
  .box { background: #fff; border: 1px solid var(--line-strong); border-radius: 6px; width: min(720px, 94vw); max-height: 88vh; display: flex; flex-direction: column; padding: 14px 16px; }
  .head { gap: 8px; align-items: center; }
  h2 { font-size: 15px; margin: 0; }
  .head label { display: flex; gap: 6px; align-items: center; text-transform: none; letter-spacing: 0; color: inherit; margin: 0; }
  .head select { width: auto; }
  .list { overflow: auto; border-top: 1px solid var(--line); margin-top: 4px; }
  .tool { padding: 10px 2px; border-bottom: 1px solid var(--line); display: grid; gap: 3px; }
  .top { gap: 6px; align-items: center; flex-wrap: wrap; }
  .chip { font-size: 11px; border: 1px solid var(--line-strong); border-radius: 9px; padding: 0 6px; color: #444; }
  .net { font-size: 11px; border-radius: 9px; padding: 0 6px; background: #fff2d6; color: #7a5200; }
  .keychip { font-size: 11px; border-radius: 9px; padding: 0 6px; background: #e8efff; color: #1e3f8a; margin-right: 4px; }
  .cmd { color: #555; word-break: break-all; }
  .ok { color: #1d7a36; font-size: 12px; }
  .warn { color: #a0461d; }
  .small { font-size: 12px; }
  .mono { font-family: var(--mono, monospace); }
  .link { background: none; border: 0; padding: 0; color: #1e5fd2; cursor: pointer; font-size: 12px; }
  .foot { gap: 10px; align-items: center; margin-top: 10px; flex-wrap: wrap; }
</style>
