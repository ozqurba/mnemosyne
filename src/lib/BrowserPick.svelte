<script lang="ts">
  // Which browser opens links from the board. The site sees that browser: its IP (or VPN,
  // or Tor), cookies and accounts. Asked once, changed from the name at the top left.
  import { onMount } from "svelte";
  import { api, type Browser } from "./api";
  import { app, linkPrefs } from "./state.svelte";

  let list = $state<Browser[]>([]);
  let loaded = $state(false);
  const p = linkPrefs();
  let pick = $state(p.browser);
  let priv = $state(p.private);
  const chosen = $derived(list.find((b) => b.id === pick));

  onMount(async () => {
    list = await api.browsers().catch(() => []);
    loaded = true;
    if (!pick) pick = (list.find((b) => b.always_private) ?? list.find((b) => b.private) ?? { id: "system" }).id;
  });

  function save() {
    localStorage.setItem("browser", pick);
    localStorage.setItem("browser-name", chosen?.name ?? "the default browser");
    localStorage.setItem("browser-private", priv ? "1" : "0");
    app.pickBrowser?.resolve(true);
  }
</script>

<!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
<div class="back" onclick={(e) => e.target === e.currentTarget && app.pickBrowser?.resolve(false)}>
  <div class="box" role="dialog" aria-label="Open links in">
    <h2>Open links in</h2>
    <p class="muted small">
      The site sees this browser: your IP (or VPN, or Tor), its cookies and the accounts signed in there.
      For cases, a browser you use only for them is safest.
    </p>
    {#if !loaded}<p class="muted">Looking for browsers…</p>{/if}
    {#each list as b (b.id)}
      <label class="opt">
        <input type="radio" name="browser" value={b.id} bind:group={pick} />
        <span><strong>{b.name}</strong>{#if b.always_private} <span class="ok">every window private</span>{/if}<br /><span class="muted small path">{b.path}</span></span>
      </label>
    {/each}
    <label class="opt">
      <input type="radio" name="browser" value="system" bind:group={pick} />
      <span><strong>The default browser</strong><br /><span class="muted small">Whatever the system opens links with; not private.</span></span>
    </label>
    {#if chosen?.private && !chosen.always_private}
      <label class="opt"><input type="checkbox" bind:checked={priv} /><span>Private window (no history or cookies kept)</span></label>
    {/if}
    <div class="row foot">
      <span class="grow"></span>
      <button onclick={() => app.pickBrowser?.resolve(false)}>Cancel</button>
      <button class="primary" onclick={save} disabled={!pick}>Use this</button>
    </div>
  </div>
</div>

<style>
  .back { position: fixed; inset: 0; z-index: 150; background: rgba(0, 0, 0, 0.35); display: grid; place-items: center; }
  .box { background: #fff; border: 1px solid var(--line-strong); border-radius: 6px; width: min(480px, 94vw); max-height: 88vh; overflow: auto; padding: 14px 16px; }
  h2 { font-size: 15px; margin: 0 0 8px; }
  .opt { display: grid; grid-template-columns: 22px 1fr; gap: 6px; align-items: start; margin: 0 0 10px; color: inherit; font-size: 13px; text-transform: none; letter-spacing: 0; cursor: pointer; }
  .opt input { width: auto; margin: 3px 0 0; }
  .small { font-size: 12px; }
  .path { word-break: break-all; }
  .ok { color: #1d7a36; font-size: 11px; margin-left: 4px; }
  .foot { gap: 8px; margin-top: 6px; }
</style>
