<script lang="ts">
  // Case report (M19): pick what goes in, write the findings, save one HTML page in exports/.
  import type { Core } from "cytoscape";
  import { api, errText } from "./api";
  import { app, toast, plural } from "./state.svelte";
  import { buildReport, pickNodes, DEFAULT_OPTS, type ReportOpts } from "./report";

  let { cy, onclose }: { cy: Core; onclose: () => void } = $props();

  const saved = (() => { try { return { ...DEFAULT_OPTS, ...JSON.parse(localStorage.getItem("report-opts") ?? "{}") }; } catch { return { ...DEFAULT_OPTS }; } })();
  const selected = app.selection.filter((s) => s.kind === "entity").map((s) => s.id);
  let opts = $state<ReportOpts>({ ...saved, scope: selected.length ? "selected" : "all" });
  let summary = $state("");
  let busy = $state(false);
  let done = $state<{ file: string; dir: string } | null>(null);

  api.reportSummary(null).then((t) => (summary = t)).catch(() => {});

  const count = $derived(pickNodes(app.graph, selected, opts).size);

  /** Show only what is in the report while its picture is made. */
  function showOnly(ids: Set<number>) {
    const inIt = (id: string) => ids.has(Number(id.slice(1)));
    const gone = cy.nodes(".entity").filter((n) => !inIt(n.id()));
    const cards = cy.nodes(".card").filter((c) => {
      const pinned = c.connectedEdges(".pin").connectedNodes(".entity").map((n) => n.id());
      // A selection report shows only evidence on its nodes; a whole-case one also loose notes.
      return opts.scope === "selected" ? !pinned.some(inIt) : pinned.length > 0 && !pinned.some(inIt);
    });
    const hide = gone.union(cards).union(gone.connectedEdges()).union(cards.connectedEdges());
    hide.style("display", "none");
    const sel = cy.$(":selected");
    sel.unselect(); // the picture shows the board, not what is selected now
    return () => { hide.removeStyle("display"); sel.select(); };
  }

  /** Photo cards as data: URLs while the picture is made (see ExportDialog). */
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
    if (swapped.length) await new Promise((r) => setTimeout(r, 400));
    return () => { for (const [id, old] of swapped) cy.getElementById(id).data("image", old); };
  }

  async function run() {
    if (!count) return toast("Nothing to report: no nodes in it", true);
    localStorage.setItem("report-opts", JSON.stringify({ ...opts, scope: undefined }));
    busy = true;
    try {
      await api.reportSummary(summary);
      const [sources, info] = await Promise.all([api.sourcesAll(), api.appInfo()]);
      const ids = pickNodes(app.graph, selected, opts);
      const { html, cards } = buildReport({
        title: app.caseInfo?.title ?? "Case", question: app.caseInfo?.question ?? "", summary,
        g: app.graph, sources, selected, opts,
        generated: new Date().toISOString().replace(/\.\d+Z$/, "Z"), version: info.version,
        graphFile: opts.graph ? "graph.png" : "",
      });
      const file = await api.reportWrite(html, cards);
      const dir = file.replace(/[\\/]report\.html$/, "");
      if (opts.graph) {
        const restore = showOnly(ids);
        const unembed = await embedPhotos();
        try {
          const blob = (await cy.png({ output: "blob-promise", full: true, scale: 2, bg: "#ffffff", maxWidth: 8000, maxHeight: 8000 })) as Blob;
          await api.exportFile(new Uint8Array(await blob.arrayBuffer()), dir, "graph.png");
        } finally {
          unembed();
          restore();
        }
      }
      done = { file, dir };
    } catch (e) {
      toast(errText(e), true);
    } finally {
      busy = false;
    }
  }

  function onKey(ev: KeyboardEvent) {
    if (ev.key === "Escape") { ev.preventDefault(); onclose(); }
  }
</script>

<svelte:window onkeydown={onKey} />

<div class="back" role="presentation" onclick={onclose}>
  <div class="box" role="dialog" aria-label="Report" tabindex="-1" onclick={(e) => e.stopPropagation()} onkeydown={() => {}}>
    <h2>Case report</h2>
    {#if !done}
      <div class="row scope">
        <label class="radio"><input type="radio" bind:group={opts.scope} value="all" /> Whole case</label>
        <label class="radio" class:off={!selected.length}><input type="radio" bind:group={opts.scope} value="selected" disabled={!selected.length} /> {selected.length ? plural(selected.length, "selected node") : "Selected nodes (none selected)"}</label>
        {#if opts.scope === "selected"}<label class="radio"><input type="checkbox" bind:checked={opts.neighbours} /> and what they link to</label>{/if}
      </div>
      <label for="r-sum">Findings <span class="muted">(your own words, at the top; kept with the case)</span></label>
      <textarea id="r-sum" rows="6" bind:value={summary} placeholder="What was found, how sure you are, what is still open."></textarea>
      <div class="grid">
        <label class="opt"><input type="checkbox" bind:checked={opts.graph} /> Graph picture</label>
        <label class="opt"><input type="checkbox" bind:checked={opts.evidence} /> Photos and notes</label>
        <label class="opt"><input type="checkbox" bind:checked={opts.timeline} /> Timeline</label>
        <label class="opt"><input type="checkbox" bind:checked={opts.sources} /> Where each node came from</label>
        <label class="opt"><input type="checkbox" checked={!opts.people} onchange={(e) => (opts.people = !e.currentTarget.checked)} /> Leave out people</label>
      </div>
      <div class="row foot">
        <span class="muted small">{plural(count, "node")} · one HTML page in <span class="mono">exports/</span>; print it to PDF from a browser</span>
        <span class="grow"></span>
        <button onclick={onclose}>Cancel</button>
        <button class="primary" onclick={run} disabled={busy || !count}>{busy ? "Making…" : "Make report"}</button>
      </div>
    {:else}
      <p>Saved the report. It loads nothing from the web; to make a PDF, open it and print to a file.</p>
      <p class="mono muted small path">{done.file}</p>
      <div class="row foot">
        <span class="grow"></span>
        <button onclick={() => done && api.openFolder(done.dir).catch((e) => toast(errText(e), true))}>Open folder</button>
        <button onclick={() => done && api.reportOpen(done.file).catch((e) => toast(errText(e), true))}>Open report</button>
        <button class="primary" onclick={onclose}>Done</button>
      </div>
    {/if}
  </div>
</div>

<style>
  .back { position: fixed; inset: 0; z-index: 140; background: rgba(0, 0, 0, 0.35); display: grid; place-items: center; }
  .box { background: #fff; border: 1px solid var(--line-strong); border-radius: 6px; width: min(560px, 94vw); padding: 14px 16px; }
  h2 { font-size: 15px; margin: 0 0 10px; }
  .scope { flex-wrap: wrap; gap: 4px 14px; }
  .radio { display: inline-flex; align-items: center; gap: 5px; margin: 0; color: inherit; font-size: 13px; text-transform: none; letter-spacing: 0; cursor: pointer; }
  .radio input, .opt input { width: auto; margin: 0; }
  .off { color: var(--muted); }
  textarea { width: 100%; box-sizing: border-box; resize: vertical; }
  .grid { display: grid; grid-template-columns: 1fr 1fr; gap: 6px 12px; margin: 10px 0 4px; }
  .opt { display: flex; align-items: center; gap: 6px; margin: 0; color: inherit; font-size: 13px; text-transform: none; letter-spacing: 0; cursor: pointer; }
  .foot { gap: 8px; margin-top: 10px; }
  .small { font-size: 12px; }
  .path { word-break: break-all; }
</style>
