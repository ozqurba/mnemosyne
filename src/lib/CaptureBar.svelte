<script lang="ts">
  // Shown while a web page is open in the capture window.
  import { api, errText } from "./api";
  import { app, reload, toast } from "./state.svelte";

  let lookup = $state(localStorage.getItem("cap-lookup") === "1");
  let save = $state(localStorage.getItem("cap-save") === "1");
  $effect(() => {
    localStorage.setItem("cap-lookup", lookup ? "1" : "0");
    localStorage.setItem("cap-save", save ? "1" : "0");
  });

  async function take() {
    if (!app.capture) return;
    app.capture.state = "saving";
    try {
      const r = await api.captureTake(lookup, save);
      app.capture = null;
      await reload();
      app.selection = [{ kind: "card", id: r.card.id }];
      const extra = r.archive_url ? " · archive.org copy found" : lookup || save ? " · no archive.org copy" : "";
      toast(`Page saved: picture and HTML with SHA-256${r.partial ? " (visible part only)" : ""}${extra}`);
    } catch (e) {
      toast(errText(e), true);
      if (app.capture) app.capture.state = "loaded";
    }
  }
  async function cancel() {
    await api.captureCancel().catch(() => {});
    app.capture = null;
  }
</script>

{#if app.capture}
  <div class="bar">
    <div class="top">
      <strong>Web capture</strong>
      <span class="mono url" title={app.capture.url}>{app.capture.url}</span>
      <span class="state" class:ready={app.capture.state === "loaded"}>
        {app.capture.state === "loading" ? "Loading…" : app.capture.state === "saving" ? "Saving…" : "Ready"}
      </span>
    </div>
    <p class="muted">
      The page opens in its own private window, loaded from your connection (the site sees your IP).
      Close banners or log in there if needed, then press Capture.
    </p>
    <label><input type="checkbox" bind:checked={lookup} /> Look up a copy on archive.org <span class="muted">(sends the address to archive.org)</span></label>
    <label><input type="checkbox" bind:checked={save} /> Ask archive.org to save it now <span class="muted">(the copy is public)</span></label>
    <div class="btns">
      <button class="ghost" onclick={cancel} disabled={app.capture.state === "saving"}>Cancel</button>
      <button class="primary" onclick={take} disabled={app.capture.state === "saving"}>Capture</button>
    </div>
  </div>
{/if}

<style>
  .bar {
    position: absolute; z-index: 40; top: 52px; left: 50%; transform: translateX(-50%); width: min(560px, 92%);
    background: #fff; border: 1px solid var(--line-strong); border-radius: 6px; padding: 10px 12px;
    box-shadow: 0 6px 20px rgba(0, 0, 0, 0.12);
  }
  .top { display: flex; gap: 8px; align-items: baseline; }
  .url { flex: 1; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; font-size: 12px; }
  .state { font-size: 12px; color: var(--muted); }
  .state.ready { color: #1e7d34; font-weight: 600; }
  p { margin: 6px 0; font-size: 12px; }
  label { display: flex; gap: 6px; align-items: center; margin: 2px 0; color: var(--text); font-size: 13px; }
  label input { width: auto; }
  .btns { display: flex; justify-content: flex-end; gap: 6px; margin-top: 8px; }
</style>
