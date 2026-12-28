<script lang="ts">
  // API keys the user brings. The value goes from this box to the system's key store and is
  // never shown again: only its last four characters, to tell keys apart.
  import { onMount } from "svelte";
  import { api, errText, type KeyInfo } from "./api";
  import { app, ask, toast } from "./state.svelte";

  let list = $state<KeyInfo[]>([]);
  let loaded = $state(false);
  let os = $state("");
  let editing = $state<string | null>(null);
  let value = $state("");
  let newName = $state("");
  let busy = $state(false);

  const store = $derived(
    os === "macOS" ? "the macOS Keychain" : os === "Windows" ? "Windows Credential Manager" : "the system key store (KWallet, GNOME Keyring or KeePassXC)",
  );

  async function load() {
    busy = true;
    list = await api.keys().catch((e) => (toast(errText(e), true), []));
    busy = false;
    loaded = true;
  }
  onMount(async () => {
    os = (await api.appInfo().catch(() => null))?.os ?? "";
    load();
  });

  async function save(name: string) {
    if (!value.trim()) return;
    busy = true;
    try {
      await api.keySet(name, value);
      toast(`${name} key saved in ${store.replace(/ \(.*/, "")}`);
      editing = null;
      newName = "";
    } catch (e) {
      toast(errText(e), true);
    } finally {
      value = ""; // never kept in the page
      busy = false;
    }
    load();
  }
  async function remove(k: KeyInfo) {
    if (!(await ask(`Remove the ${k.title} key from ${store}?\n\nTools that need it stop working until you add it again.`, "Remove"))) return;
    try {
      await api.keyRemove(k.name);
    } catch (e) {
      toast(errText(e), true);
    }
    load();
  }
  const close = () => ((value = ""), (app.keysOpen = false));
  const go = (url: string) => api.openUrl(url).catch((e) => toast(errText(e), true));
</script>

<svelte:window onkeydown={(e) => e.key === "Escape" && !app.ask && close()} />

<!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
<div class="back" onclick={(e) => e.target === e.currentTarget && close()}>
  <div class="box" role="dialog" aria-label="API keys">
    <div class="row head"><h2>API keys</h2><span class="grow"></span><button class="ghost" title="Close (Esc)" onclick={close}>×</button></div>
    <p class="muted small">
      Keys are kept in {store}, never in a file, a case or an export, and are not shown again.
      A key goes only to its own service, when a tool that needs it runs. There is no Mnemosyne server.
    </p>
    {#if !loaded}<p class="muted">Opening the key store… (it may ask you to unlock it)</p>{/if}
    <div class="list">
      {#each list as k (k.name)}
        <div class="key">
          <div class="row top">
            <strong>{k.title}</strong>
            <span class="mono muted small">{k.name}</span>
            <span class="grow"></span>
            {#if k.set}<span class="ok small">Saved {k.hint}</span>{:else if k.hint}<span class="warn small">{k.hint}</span>{:else}<span class="muted small">Not set</span>{/if}
          </div>
          {#if editing === k.name}
            <div class="row edit">
              <!-- svelte-ignore a11y_autofocus -->
              <input type="password" autocomplete="off" spellcheck="false" placeholder="Paste the key" bind:value autofocus
                onkeydown={(e) => { if (e.key === "Enter") save(k.name); if (e.key === "Escape") { e.stopPropagation(); editing = null; value = ""; } }} />
              <button class="primary" disabled={busy || !value.trim()} onclick={() => save(k.name)}>Save</button>
              <button onclick={() => ((editing = null), (value = ""))}>Cancel</button>
            </div>
          {:else}
            <div class="row acts small">
              <button onclick={() => ((editing = k.name), (value = ""))}>{k.set ? "Replace" : "Add key"}</button>
              {#if k.set || k.hint}<button class="ghost danger" onclick={() => remove(k)}>Remove</button>{/if}
              {#if k.get_url}<button class="link" onclick={() => go(k.get_url)}>Get a key</button>{/if}
              {#if k.saved}<span class="muted">saved {k.saved}</span>{/if}
            </div>
          {/if}
        </div>
      {/each}
    </div>
    <div class="row other">
      <input placeholder="Other key name, for your own tools: my-service" bind:value={newName} />
      <button disabled={!/^[a-z0-9_-]{1,40}$/.test(newName)} onclick={() => { editing = newName; list = [...list.filter((k) => k.name !== newName), { name: newName, title: newName, get_url: "", set: false, saved: "", hint: "" }]; }}>Add</button>
    </div>
    <p class="muted small">In a tool file, <span class="mono">{"{key:shodan}"}</span> stands for a key: in a <span class="mono">[request]</span>, or in <span class="mono">env</span> for a script.</p>
  </div>
</div>

<style>
  .back { position: fixed; inset: 0; z-index: 145; background: rgba(0, 0, 0, 0.35); display: grid; place-items: center; }
  .box { background: #fff; border: 1px solid var(--line-strong); border-radius: 6px; width: min(600px, 94vw); max-height: 88vh; display: flex; flex-direction: column; padding: 14px 16px; }
  .head { align-items: center; }
  h2 { font-size: 15px; margin: 0; }
  .list { overflow: auto; border-top: 1px solid var(--line); }
  .key { padding: 8px 2px; border-bottom: 1px solid var(--line); display: grid; gap: 4px; }
  .top, .acts, .edit, .other { gap: 8px; align-items: center; }
  .edit input { flex: 1; }
  .other { margin-top: 10px; }
  .other input { flex: 1; }
  .small { font-size: 12px; }
  .mono { font-family: var(--mono, monospace); }
  .ok { color: #1d7a36; }
  .warn { color: #a0461d; }
  .danger { color: #b3261e; }
  .link { background: none; border: 0; padding: 0; color: #1e5fd2; cursor: pointer; font-size: 12px; }
</style>
