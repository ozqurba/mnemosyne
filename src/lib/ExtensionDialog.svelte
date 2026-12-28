<script lang="ts">
  // Set up the browser extension: the browser may then start Mnemosyne to talk to it (no
  // network port). The extension itself is loaded in the browser by the user.
  import { onMount } from "svelte";
  import { api, errText, type ExtTarget } from "./api";
  import { app, toast } from "./state.svelte";

  let list = $state<ExtTarget[]>([]);
  let loaded = $state(false);
  let done = $state<{ t: ExtTarget; dir: string } | null>(null);
  const shown = $derived(list.filter((t) => t.found || t.ready));

  const load = async () => {
    list = await api.extTargets().catch((e) => (toast(errText(e), true), []));
    loaded = true;
  };
  onMount(load);

  async function setup(t: ExtTarget) {
    try {
      const dir = await api.extSetup(t.id);
      done = { t, dir };
      load();
    } catch (e) {
      toast(errText(e), true);
    }
  }
  async function remove(t: ExtTarget) {
    await api.extRemove(t.id).catch((e) => toast(errText(e), true));
    if (done?.t.id === t.id) done = null;
    load();
  }
  const copy = (s: string) => api.clipboardSetText(s).then(() => toast("Copied")).catch((e) => toast(errText(e), true));
  const page = (t: ExtTarget) =>
    t.firefox ? "about:debugging#/runtime/this-firefox" : ({ brave: "brave://extensions", edge: "edge://extensions", vivaldi: "vivaldi://extensions" } as Record<string, string>)[t.id] ?? "chrome://extensions";
  const close = () => (app.extOpen = false);
</script>

<svelte:window onkeydown={(e) => e.key === "Escape" && close()} />

<!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
<div class="back" onclick={(e) => e.target === e.currentTarget && close()}>
  <div class="box" role="dialog" aria-label="Browser extension">
    <div class="row head"><h2>Browser extension</h2><span class="grow"></span><button class="ghost" title="Close (Esc)" onclick={close}>×</button></div>
    <p class="muted small">
      On a profile or any page, click the Mnemosyne button in the browser, pick the case and the node, and it reads
      the page: emails, phones, profiles on other sites, wallets, IPs, and where what the case already knows appears.
      What you tick comes here for review, with a screenshot as evidence. It reads only the tab you click it on,
      and talks only to Mnemosyne on this computer, without a network port.
    </p>

    {#if !loaded}<p class="muted">Looking for browsers…</p>{/if}
    {#each shown as t (t.id)}
      <div class="row t">
        <strong>{t.name}</strong>
        {#if t.ready}<span class="ok small">Set up</span>{/if}
        <span class="grow"></span>
        {#if t.flatpak}
          <span class="warn small" title="A Flatpak browser cannot start programs outside its sandbox">Flatpak: not possible</span>
        {:else}
          <button class={t.ready ? "" : "primary"} onclick={() => setup(t)}>{t.ready ? "Set up again" : "Set up"}</button>
          {#if t.ready}<button class="ghost danger" onclick={() => remove(t)}>Remove</button>{/if}
        {/if}
      </div>
    {/each}
    {#if loaded && !shown.length}<p class="muted">No Firefox, LibreWolf, Chromium, Chrome, Brave, Vivaldi or Edge found.</p>{/if}

    {#if done}
      <div class="steps">
        <strong>Now load it in {done.t.name}:</strong>
        <ol>
          <li>Open <span class="mono">{page(done.t)}</span> <button class="link" onclick={() => done && copy(page(done.t))}>copy</button></li>
          {#if done.t.firefox}
            <li>Press <em>Load Temporary Add-on…</em> and choose <span class="mono">manifest.json</span> in
              <span class="mono path">{done.dir}</span> <button class="link" onclick={() => done && copy(done.dir)}>copy</button></li>
            <li>Firefox forgets a temporary add-on when it closes. To keep it, the add-on has to be signed by Mozilla (free, see the README).</li>
          {:else}
            <li>Turn on <em>Developer mode</em> (top right), press <em>Load unpacked</em> and choose
              <span class="mono path">{done.dir}</span> <button class="link" onclick={() => done && copy(done.dir)}>copy</button></li>
            <li>Pin the Mnemosyne button from the puzzle-piece menu.</li>
          {/if}
        </ol>
        <button onclick={() => done && api.openFolder(done.dir)}>Open the folder</button>
      </div>
    {/if}
  </div>
</div>

<style>
  .back { position: fixed; inset: 0; z-index: 145; background: rgba(0, 0, 0, 0.35); display: grid; place-items: center; }
  .box { background: #fff; border: 1px solid var(--line-strong); border-radius: 6px; width: min(560px, 94vw); max-height: 88vh; overflow: auto; padding: 14px 16px; }
  .head { align-items: center; }
  h2 { font-size: 15px; margin: 0; }
  .t { gap: 8px; align-items: center; padding: 7px 2px; border-bottom: 1px solid var(--line); }
  .steps { margin-top: 12px; padding: 10px 12px; background: #f6f8fc; border: 1px solid var(--line); border-radius: 6px; }
  ol { margin: 6px 0 10px; padding-left: 20px; }
  li { margin: 4px 0; }
  .small { font-size: 12px; }
  .mono { font-family: var(--mono, monospace); font-size: 12px; }
  .path { word-break: break-all; }
  .ok { color: #1d7a36; }
  .warn { color: #a0461d; }
  .danger { color: #b3261e; }
  .link { background: none; border: 0; padding: 0; color: #1e5fd2; cursor: pointer; font-size: 12px; }
</style>
