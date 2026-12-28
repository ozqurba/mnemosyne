<script lang="ts">
  // Version, and a check for a newer release on GitHub. Nothing is sent unless asked:
  // the check runs on the button, or at start only if the box is ticked.
  import { onMount } from "svelte";
  import { api, errText, type AppInfo, type UpdateInfo } from "./api";
  import { app, chooseBrowser, linkPrefs, toast } from "./state.svelte";

  let open = $state(false);
  let info = $state<AppInfo | null>(null);
  let upd = $state<UpdateInfo | null>(null);
  let busy = $state(false);
  let prefs = $state(linkPrefs());
  async function change() {
    open = false;
    await chooseBrowser();
    prefs = linkPrefs();
  }
  let atStart = $state(localStorage.getItem("update-at-start") === "1");
  $effect(() => localStorage.setItem("update-at-start", atStart ? "1" : "0"));

  async function check(quiet = false) {
    busy = true;
    try {
      upd = await api.updateCheck();
      if (upd.newer) toast(`Mnemosyne ${upd.latest} is out (you have ${upd.current}). Click the name at the top left.`);
      else if (!quiet) toast(upd.latest ? `Up to date (${upd.current})` : "No release published yet");
    } catch (e) {
      if (!quiet) toast(errText(e), true);
    } finally {
      busy = false;
    }
  }
  // Third-party licences: written at build time (scripts/licenses.mjs), read only when asked.
  let notices = $state<string | null>(null);
  async function showNotices() {
    try {
      notices = await api.thirdPartyLicenses();
    } catch (e) {
      notices = String(e);
    }
  }

  let installing = $state(false);
  async function install() {
    installing = true;
    try {
      await api.updateInstall(); // restarts on success
    } catch (e) {
      toast(errText(e), true);
    } finally {
      installing = false;
    }
  }
  const go = (url: string) => api.openUrl(url).catch((e) => toast(errText(e), true));
  onMount(async () => {
    info = await api.appInfo().catch(() => null);
    if (atStart) check(true);
  });
</script>

<span class="about">
  <button class="ghost brand" onclick={() => (open = !open)} title="Version and updates">
    Mnemosyne{#if upd?.newer}<span class="dot" title="A newer version is out"></span>{/if}
  </button>
  {#if open}
    <div class="pop">
      <div><strong>Mnemosyne {info?.version ?? ""}</strong> <span class="muted">· {info?.os ?? ""}</span></div>
      <div class="muted small">Detective board. MIT licence. <button class="link" onclick={() => info && go(info.homepage)}>{info?.homepage}</button></div>
      <div class="muted small"><button class="link" onclick={showNotices}>Third-party licences</button></div>
      {#if upd?.newer && upd.installable}
        <p class="new">Version {upd.latest} is out. <button class="link" onclick={() => upd && go(upd.url)}>What is new</button></p>
        <div class="row"><button class="primary" onclick={install} disabled={installing}>{installing ? "Downloading…" : "Install and restart"}</button></div>
        <p class="muted small">The download is checked against Mnemosyne's signing key before it is installed.</p>
      {:else if upd?.newer}
        <p class="new">Version {upd.latest} is out. <button class="link" onclick={() => upd && go(upd.url)}>Download it</button>
          {#if info?.os === "Linux"}, or run <span class="mono">./install.sh</span> again in a fresh copy of the source{/if}.</p>
      {:else if upd}
        <p class="muted small">{upd.latest ? `Up to date: ${upd.latest} is the newest release.` : "No release published yet."}</p>
      {/if}
      <div class="row">
        <button onclick={() => check()} disabled={busy}>{busy ? "Checking…" : "Check for updates"}</button>
      </div>
      <label class="small"><input type="checkbox" bind:checked={atStart} /> Check when Mnemosyne starts</label>
      <hr />
      <div class="small">Links open in <strong>{prefs.browser ? (prefs.browser === "system" ? "the default browser" : prefs.name + (prefs.private ? ", private" : "")) : "a browser you pick the first time"}</strong>
        · <button class="link" onclick={change}>Change</button></div>
      <div class="small">API keys for Shodan, VirusTotal… · <button class="link" onclick={() => ((open = false), (app.keysOpen = true))}>Keys</button></div>
      <div class="small">Read pages into a case from Firefox or Chromium · <button class="link" onclick={() => ((open = false), (app.extOpen = true))}>Browser extension</button></div>
      <p class="muted small">The check asks api.github.com for the newest release; GitHub sees your IP. It never runs unless you press the button or tick the box.</p>
    </div>
  {/if}
</span>

{#if notices !== null}
  <div class="notices-back" role="presentation" onclick={() => (notices = null)}>
    <div class="notices" role="dialog" aria-label="Third-party licences" tabindex="-1" onclick={(e) => e.stopPropagation()} onkeydown={(e) => e.key === "Escape" && (notices = null)}>
      <div class="row"><strong class="grow">Third-party licences</strong><button onclick={() => (notices = null)}>Close</button></div>
      <pre>{notices}</pre>
    </div>
  </div>
{/if}

<style>
  .about { position: relative; }
  hr { border: 0; border-top: 1px solid var(--line); width: 100%; margin: 2px 0; }
  .brand { font-weight: 700; letter-spacing: 0.02em; padding: 2px 6px; }
  .dot { display: inline-block; width: 7px; height: 7px; border-radius: 50%; background: #d23030; margin-left: 5px; vertical-align: top; }
  /* fixed: the header clips anything that overflows it */
  .pop { white-space: normal; position: fixed; z-index: 60; top: 38px; left: 8px; width: 340px; background: #fff; border: 1px solid var(--line-strong); border-radius: 6px; padding: 10px 12px; box-shadow: 0 6px 20px rgba(0,0,0,.12); display: flex; flex-direction: column; gap: 6px; }
  .small { font-size: 12px; }
  .new { margin: 0; color: #1e5fd2; }
  p { margin: 0; }
  label { display: flex; gap: 6px; align-items: center; }
  label input { width: auto; }
  .row { display: flex; gap: 6px; }
  .link { border: 0; background: none; padding: 0; color: #1e5fd2; text-decoration: underline; cursor: pointer; font: inherit; }
  .notices-back { position: fixed; inset: 0; z-index: 170; background: rgba(0, 0, 0, 0.35); display: grid; place-items: center; }
  .notices { background: #fff; border: 1px solid var(--line-strong); border-radius: 6px; width: min(860px, 94vw); height: 86vh; display: flex; flex-direction: column; padding: 12px 14px; }
  .notices pre { flex: 1; overflow: auto; margin: 8px 0; font-size: 12px; white-space: pre-wrap; border: 1px solid var(--line); padding: 8px; }
</style>
