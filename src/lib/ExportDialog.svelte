<script lang="ts" module>
  import cytoscape from "cytoscape";
  // @ts-expect-error: no type declarations for this plugin
  import svgExport from "cytoscape-svg";
  cytoscape.use(svgExport); // once, when the module loads
</script>

<script lang="ts">
  import type { Core } from "cytoscape";
  import { api, errText, PEOPLE } from "./api";
  import { app, toast } from "./state.svelte";

  let { cy, onclose }: { cy: Core; onclose: () => void } = $props();

  let png = $state(localStorage.getItem("exp-png") !== "0");
  let svg = $state(localStorage.getItem("exp-svg") === "1");
  let tables = $state(localStorage.getItem("exp-tables") !== "0");
  let skipPeople = $state(localStorage.getItem("exp-people") === "1");
  let busy = $state(false);
  let done = $state<{ dir: string; files: string[] } | null>(null);

  const people = $derived(app.graph.entities.filter((e) => PEOPLE.includes(e.type)).length);

  /** Hide people (and cards that only point at people) while a picture is made. */
  function hidePeople() {
    if (!skipPeople) return () => {};
    const ppl = cy.nodes(".entity").filter((n) => PEOPLE.includes(n.data("type")));
    const cards = cy.nodes(".card").filter((c) => {
      const pinned = c.connectedEdges(".pin").connectedNodes(".entity");
      return pinned.length > 0 && pinned.every((n) => PEOPLE.includes(n.data("type")));
    });
    const gone = ppl.union(cards).union(ppl.connectedEdges()).union(cards.connectedEdges());
    gone.style("display", "none");
    return () => gone.removeStyle("display");
  }

  /** Swap photo cards to data: URLs while a picture is made (see photo_data_url). */
  async function embedPhotos() {
    const swapped: [string, string][] = [];
    for (const c of app.graph.cards) {
      if (c.kind !== "photo" || !c.entities.length) continue;
      const n = cy.getElementById(`c${c.id}`);
      if (n.empty() || n.style("display") === "none") continue;
      const url = await api.photoDataUrl(c.path);
      const img = new Image();
      img.src = url;
      await img.decode().catch(() => {});
      swapped.push([n.id(), n.data("image")]);
      n.data("image", url);
    }
    if (swapped.length) await new Promise((r) => setTimeout(r, 400)); // let the graph load them
    return () => { for (const [id, old] of swapped) cy.getElementById(id).data("image", old); };
  }

  async function run() {
    if (!png && !svg && !tables) return toast("Tick at least one", true);
    localStorage.setItem("exp-png", png ? "1" : "0");
    localStorage.setItem("exp-svg", svg ? "1" : "0");
    localStorage.setItem("exp-tables", tables ? "1" : "0");
    localStorage.setItem("exp-people", skipPeople ? "1" : "0");
    busy = true;
    const files: string[] = [];
    let dir = "";
    try {
      if (tables) {
        dir = await api.exportTables(skipPeople);
        files.push("nodes.csv", "links.csv", "evidence.csv", "constellation.csv", "README.txt");
      }
      const restore = hidePeople();
      const unembed = png || svg ? await embedPhotos() : () => {};
      try {
        if (png) {
          const blob = (await cy.png({ output: "blob-promise", full: true, scale: 2, bg: "#ffffff", maxWidth: 12000, maxHeight: 12000 })) as Blob;
          dir = await api.exportFile(new Uint8Array(await blob.arrayBuffer()), dir, "graph.png");
          files.push("graph.png");
        }
        if (svg) {
          const text: string = (cy as any).svg({ full: true, scale: 1, bg: "#ffffff" });
          dir = await api.exportFile(new TextEncoder().encode(text), dir, "graph.svg");
          files.push("graph.svg");
        }
      } finally {
        unembed();
        restore();
      }
      done = { dir, files };
    } catch (e) {
      toast(errText(e), true);
    } finally {
      busy = false;
    }
  }

  function onKey(ev: KeyboardEvent) {
    if (ev.key === "Escape") { ev.preventDefault(); onclose(); }
    else if (ev.key === "Enter" && !done && !busy) { ev.preventDefault(); run(); }
  }
</script>

<svelte:window onkeydown={onKey} />

<div class="back" role="presentation" onclick={onclose}>
  <div class="box" role="dialog" aria-label="Export" tabindex="-1" onclick={(e) => e.stopPropagation()} onkeydown={() => {}}>
    <h2>Export</h2>
    {#if !done}
      <label class="opt"><input type="checkbox" bind:checked={png} /> <span><strong>Graph picture (PNG)</strong><br /><span class="muted">The whole graph at 2× size, with photos and notes.</span></span></label>
      <label class="opt"><input type="checkbox" bind:checked={svg} /> <span><strong>Graph drawing (SVG)</strong><br /><span class="muted">Sharp at any size; opens in a browser or Inkscape.</span></span></label>
      <label class="opt"><input type="checkbox" bind:checked={tables} /> <span><strong>Tables (CSV)</strong><br /><span class="muted">nodes, links, evidence, and constellation.csv for Constellation's Import From File.</span></span></label>
      <hr />
      <label class="opt"><input type="checkbox" bind:checked={skipPeople} /> <span><strong>Leave out people</strong><br /><span class="muted">No Person, Email, Username, Account or Phone nodes ({people} on this graph), and no links to them.</span></span></label>
      <div class="row foot">
        <span class="muted small">Saved in the case folder under <span class="mono">exports/</span></span>
        <span class="grow"></span>
        <button onclick={onclose}>Cancel</button>
        <button class="primary" onclick={run} disabled={busy}>{busy ? "Exporting…" : "Export"}</button>
      </div>
    {:else}
      <p>Saved {done.files.length} files:</p>
      <p class="mono small files">{done.files.join("  ·  ")}</p>
      <p class="mono muted small path">{done.dir}</p>
      <div class="row foot">
        <span class="grow"></span>
        <button onclick={() => done && api.openFolder(done.dir).catch((e) => toast(errText(e), true))}>Open folder</button>
        <button class="primary" onclick={onclose}>Done</button>
      </div>
    {/if}
  </div>
</div>

<style>
  .back { position: fixed; inset: 0; z-index: 140; background: rgba(0, 0, 0, 0.35); display: grid; place-items: center; }
  .box { background: #fff; border: 1px solid var(--line-strong); border-radius: 6px; width: min(480px, 94vw); padding: 14px 16px; }
  h2 { font-size: 15px; margin: 0 0 10px; }
  .opt { display: grid; grid-template-columns: 22px 1fr; gap: 6px; align-items: start; margin: 0 0 10px; color: inherit; font-size: 13px; text-transform: none; letter-spacing: 0; cursor: pointer; }
  .opt input { width: auto; margin: 3px 0 0; }
  .opt .muted { font-size: 12px; }
  hr { border: 0; border-top: 1px solid var(--line); margin: 6px 0 12px; }
  .foot { gap: 8px; margin-top: 6px; }
  .small { font-size: 12px; }
  .files { word-break: break-word; }
  .path { word-break: break-all; }
</style>
