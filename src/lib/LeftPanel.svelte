<script lang="ts">
  import ToolLibrary from "./ToolLibrary.svelte";
  import { api, fileUrl, typeColor, ENTITY_TYPES, LINK_TYPES, CONFIDENCE, type Source, type Entity, type Link } from "./api";
  import { untrack } from "svelte";
  import { app, act, ask, askPass, entityById, cardById, nameOf, toast, openLink, runToolOn } from "./state.svelte";
  import { linksOf } from "./links";
  import { errText, type ToolInfo } from "./api";
  import { visible, shortestPath, mostConnected, brokers, groups } from "./analysis";

  // ---- tools ----
  let tools = $state<ToolInfo[]>([]);
  const loadTools = () => api.tools().then((t) => (tools = t)).catch(() => {});
  let showLibrary = $state(false);
  // Re-read on every node change: tool files can be added or edited while the app runs.
  $effect(() => {
    void entity?.id;
    loadTools();
  });
  // Web capture needs WebKitGTK for now: Linux only.
  let canCapture = $state(false);
  api.appInfo().then((i) => (canCapture = i.capture)).catch(() => {});

  async function openCapture(e: Entity) {
    try {
      const url = await api.captureOpen(e.id);
      app.capture = { entity: e.id, url, state: "loading" };
    } catch (x) {
      toast(errText(x), true);
    }
  }

  async function addVisit(url: string, e: Entity) {
    try {
      await api.visitAdd([url], e.id, "");
      app.leadsTick++;
      toast("On the visit list (Leads tab)");
    } catch (x) {
      toast(errText(x), true);
    }
  }

  async function runTool(t: ToolInfo, e: Entity) {
    await runToolOn(t, e);
    if (t.custom) loadTools();
  }

  // ---- case ----
  let cTitle = $state("");
  let cQuestion = $state("");
  $effect(() => {
    cTitle = app.caseInfo?.title ?? "";
    cQuestion = app.caseInfo?.question ?? "";
  });
  // ---- lock ----
  async function lockCase() {
    const pass = await askPass({
      title: "Lock this case",
      message: "The case becomes one encrypted file. It opens only with this passphrase.\n\nIf you forget it, the case is gone: there is no way back, not even for the author of Mnemosyne.",
      confirm: true, ok: "Lock",
    });
    if (pass === null) return;
    try {
      app.caseInfo = await api.caseLock(pass);
      toast("Locked. Changes are saved encrypted every minute and when the case closes.");
    } catch (e) {
      toast(errText(e), true);
    }
  }
  async function unlockCase() {
    let error = "";
    for (;;) {
      const pass = await askPass({ title: "Remove the lock", message: "The case goes back to a plain folder that anyone using this computer account can read.", error, ok: "Remove lock" });
      if (pass === null) return;
      try {
        app.caseInfo = await api.caseUnlock(pass);
        return toast("The lock is removed: the case is a plain folder again");
      } catch (e) {
        error = errText(e);
      }
    }
  }

  async function saveCase() {
    if (!app.caseInfo || (cTitle === app.caseInfo.title && cQuestion === app.caseInfo.question)) return;
    const info = await act(() => api.caseUpdate(cTitle, cQuestion));
    if (info) app.caseInfo = info;
  }

  const sel = $derived(app.selection);
  const one = $derived(sel.length === 1 ? sel[0] : null);
  const entity = $derived(one?.kind === "entity" ? entityById(one.id) : undefined);
  const link = $derived(one?.kind === "link" ? app.graph.links.find((l) => l.id === one.id) : undefined);
  const card = $derived(one?.kind === "card" ? cardById(one.id) : undefined);
  const entLinks2 = $derived(entity ? linksOf(entity) : []);
  const selEntities = $derived(sel.filter((s) => s.kind === "entity").map((s) => entityById(s.id)).filter((e): e is Entity => !!e));

  // ---- entity form (a copy, saved with the Save button or Ctrl+Enter) ----
  let ef = $state<Entity | null>(null);
  let attrRows = $state<{ k: string; v: string }[]>([]);
  let sources = $state<Source[]>([]);
  let formId: number | null = null;
  $effect(() => {
    const e = entity;
    // Another node, or this node changed while the form had no edits: load it.
    // Edits in progress survive a reload caused by something else (linking a card, …).
    const fresh = !e || e.id !== formId;
    if (!fresh && untrack(() => dirty)) return;
    formId = e?.id ?? null;
    ef = e ? { ...e, attrs: { ...e.attrs } } : null;
    base = e ? { ...e, attrs: { ...e.attrs } } : null;
    attrRows = e ? Object.entries(e.attrs).map(([k, v]) => ({ k, v: String(v) })) : [];
    if (fresh) sources = [];
    if (e) api.sources(e.id, null).then((s) => (sources = s)).catch(() => {});
  });
  /** The node as it was when the form was filled; edits are compared with this. */
  let base = $state<Entity | null>(null);
  const dirty = $derived(
    !!ef && !!base &&
      (ef.type !== base.type || ef.value !== base.value || ef.label !== base.label ||
        ef.confidence !== base.confidence || ef.notes !== base.notes ||
        JSON.stringify(rowsToAttrs()) !== JSON.stringify(base.attrs))
  );
  function rowsToAttrs() {
    const o: Record<string, string> = {};
    for (const r of attrRows) if (r.k.trim()) o[r.k.trim()] = r.v;
    return o;
  }
  async function saveEntity() {
    if (!ef) return;
    const e = ef;
    await act(() => api.entityUpsert({ ...e, attrs: rowsToAttrs() }), "Saved");
  }

  const entLinks = $derived(entity ? app.graph.links.filter((l) => l.src === entity.id || l.dst === entity.id) : []);
  const entCards = $derived(entity ? app.graph.cards.filter((c) => c.entities.includes(entity.id)) : []);

  // ---- link form ----
  let lf = $state<Link | null>(null);
  $effect(() => {
    lf = link ? { ...link } : null;
  });
  async function saveLink() {
    if (!lf) return;
    const l = lf;
    await act(() => api.linkUpsert(l), "Saved");
  }
  async function reverseLink() {
    if (!lf) return;
    const l = lf;
    await act(() => api.linkUpsert({ ...l, src: l.dst, dst: l.src }), "Reversed");
  }

  // ---- merge ----
  let keep = $state<number | null>(null);
  $effect(() => {
    if (selEntities.length > 1 && !selEntities.some((e) => e.id === keep)) keep = selEntities[0].id;
  });
  async function merge() {
    if (keep === null) return;
    const k = keep;
    const others = selEntities.map((e) => e.id).filter((id) => id !== k);
    const r = await act(() => api.merge(k, others), `Merged ${others.length + 1} nodes`);
    if (r) app.selection = [{ kind: "entity", id: r.id }];
  }
  // ---- analysis (on what the filter shows) ----
  const shown = $derived(visible(app.graph, app.filter));
  const big = $derived(shown.entities.length > 2500);
  let brokersAsked = $state(false);
  const topLinked = $derived(mostConnected(shown, 8));
  const topBrokers = $derived(!big || brokersAsked ? brokers(shown, 8) : []);
  const parts = $derived(groups(shown));
  /** Links per node, to name each group after its busiest node. */
  const degree = $derived(new Map(mostConnected(shown, Infinity).map((r) => [r.id, r.score])));
  function findPath() {
    const [a, b] = selEntities;
    const p = shortestPath(shown, a.id, b.id);
    if (!p) return toast(`${nameOf(a.id)} and ${nameOf(b.id)} are not connected${app.filter.hidden.length || app.filter.confidence || app.filter.from || app.filter.to ? " with this filter" : ""}`, true);
    app.highlight = { ...p, kind: "path", label: `Path ${nameOf(a.id)} → ${nameOf(b.id)}: ${p.links.length} link${p.links.length === 1 ? "" : "s"}` };
  }
  function showGroup(i: number) {
    const ids = new Set(parts[i]);
    const links = shown.links.filter((l) => ids.has(l.src) && ids.has(l.dst)).map((l) => l.id);
    app.highlight = { nodes: parts[i], links, kind: "group", label: `Group ${i + 1}: ${parts[i].length} nodes` };
  }
  /** Steps of the highlighted path, with the link between each pair. */
  const steps = $derived.by(() => {
    const h = app.highlight;
    if (h?.kind !== "path") return [];
    return h.nodes.map((n, i) => {
      const l = i ? app.graph.links.find((x) => x.id === h.links[i - 1]) : undefined;
      return { node: n, via: l ? `${l.src === n ? "←" : "→"} ${l.label || l.type}` : "" };
    });
  });
  function toggleType(t: string) {
    const h = app.filter.hidden;
    app.filter.hidden = h.includes(t) ? h.filter((x) => x !== t) : [...h, t];
  }

  async function linkTwo() {
    const [a, b] = selEntities;
    const l = await act(() => api.linkUpsert({ src: a.id, dst: b.id, type: "Relationship" }), "Link created");
    if (l) app.selection = [{ kind: "link", id: l.id }];
  }

  function onFormKey(ev: KeyboardEvent, save: () => void) {
    if (ev.key === "Enter" && (ev.ctrlKey || ev.metaKey)) { ev.preventDefault(); save(); }
  }

  const counts = $derived.by(() => {
    const m = new Map<string, number>();
    for (const e of app.graph.entities) m.set(e.type, (m.get(e.type) ?? 0) + 1);
    return [...m.entries()].sort((a, b) => b[1] - a[1]);
  });

  let search = $state("");
  const found = $derived(
    search.trim().length < 2 ? [] :
      app.graph.entities.filter((e) =>
        [e.value, e.label, e.notes, ...Object.values(e.attrs)].join(" ").toLowerCase().includes(search.trim().toLowerCase())
      ).slice(0, 30)
  );
  /** Select a search result and bring it into view on the graph. */
  function pick(id: number) {
    app.selection = [{ kind: "entity", id }];
    search = "";
    window.dispatchEvent(new CustomEvent("mnemo-focus", { detail: id }));
  }
</script>

<div class="lp">
  <input class="search" placeholder="Search nodes" bind:value={search}
    onkeydown={(e) => { if (e.key === "Enter" && found.length) { e.preventDefault(); pick(found[0].id); } else if (e.key === "Escape") search = ""; }} />
  {#if found.length}
    <div class="found">
      {#each found as e (e.id)}
        <button class="ghost item" onclick={() => pick(e.id)}>
          <span class="dot" style="border-color:{typeColor(e.type)}"></span>{e.label || e.value}
          <span class="muted">{e.type}</span>
        </button>
      {/each}
    </div>
  {/if}

  {#if entity && ef}
    <h3>Node <span class="muted">#{entity.id}</span></h3>
    <div class="who" title={entity.value}><span class="dot" style="border-color:{typeColor(entity.type)}"></span><span class="muted">{entity.type}</span> {entity.label || entity.value}</div>
    <h3>Run a tool</h3>
    <div class="tools">
      {#each tools.filter((t) => t.accepts.includes(entity.type)) as t (t.id)}
        <button
          class:mine={t.custom}
          disabled={!t.available}
          title={t.available ? `${t.about}${t.custom ? `\n${t.file}` : ""}` : `${t.name} is not installed (or not in PATH)`}
          onclick={() => runTool(t, entity)}>{t.name}</button
        >
      {/each}
      {#each tools.filter((t) => t.error) as t (t.id)}
        <button class="broken" title={`${t.file}: ${t.error}`} onclick={() => toast(`${t.file}: ${t.error}`, true)}>{t.name} ⚠</button>
      {/each}
      {#if canCapture && ["URL", "Domain", "Host"].includes(entity.type)}
        <button class="capture" title="Open the page and keep a picture and the HTML as evidence" onclick={() => openCapture(entity)}>Capture page</button>
      {/if}
      <button class="ghost small muted" title="Ready-made tools to add, or write your own" onclick={() => (showLibrary = true)}>+ More tools</button>
    </div>

    {#if entLinks2.length}
      <h3>Open in browser</h3>
      <div class="open">
        {#each entLinks2 as u (u)}
          <span class="orow">
            <button class="ghost text" title={`${u}\nOpens in the browser you picked`} onclick={() => openLink(u)}>↗ {u.replace(/^https?:\/\//, "")}</button>
            <button class="ghost small muted" title="Put it on the visit list (Leads tab, below)" onclick={() => addVisit(u, entity)}>+ visit list</button>
          </span>
        {/each}
      </div>
    {/if}

    <h3>Details</h3>
    <div onkeydown={(e) => onFormKey(e, saveEntity)} role="group">
      <div class="row">
        <div style="width:45%">
          <label for="e-type">Type</label>
          <select id="e-type" bind:value={ef.type}>
            {#each ENTITY_TYPES.includes(entity.type) ? ENTITY_TYPES : [entity.type, ...ENTITY_TYPES] as t}<option value={t}>{t}</option>{/each}
          </select>
        </div>
        <div class="grow">
          <label for="e-conf">Confidence</label>
          <select id="e-conf" bind:value={ef.confidence}>
            {#each CONFIDENCE as c}<option value={c}>{c || "not set"}</option>{/each}
          </select>
        </div>
      </div>
      <label for="e-val">Value</label>
      <input id="e-val" bind:value={ef.value} />
      <label for="e-label">Label</label>
      <input id="e-label" bind:value={ef.label} placeholder="Short name shown on the graph" />
      <label for="e-notes">Notes</label>
      <textarea id="e-notes" bind:value={ef.notes} rows="4"></textarea>

      <label for="attr-0">Fields</label>
      {#each attrRows as r, i}
        <div class="row attr">
          <input id="attr-{i}" style="width:40%" bind:value={r.k} placeholder="registrar" />
          <input class="grow" bind:value={r.v} placeholder="value" />
          <button class="ghost" title="Remove field" onclick={() => attrRows.splice(i, 1)}>×</button>
        </div>
      {/each}
      <button class="ghost" onclick={() => attrRows.push({ k: "", v: "" })}>+ Add field</button>

      <div class="row actions">
        <button class="primary" onclick={saveEntity} disabled={!dirty}>Save</button>
        {#if dirty}<span class="muted">Unsaved · <kbd>Ctrl</kbd>+<kbd>Enter</kbd></span>{/if}
        <span class="grow"></span>
        <button class="danger" onclick={() => act(() => api.entityDelete(entity.id), "Node deleted")}>Delete</button>
      </div>
    </div>

    <h3>Links ({entLinks.length})</h3>
    {#each entLinks as l (l.id)}
      {@const other = l.src === entity.id ? l.dst : l.src}
      <div class="row item">
        <span class="muted">{l.src === entity.id ? "→" : "←"}</span>
        <button class="ghost grow text" onclick={() => (app.selection = [{ kind: "entity", id: other }])}>
          {nameOf(other)}
        </button>
        <button class="ghost muted small" onclick={() => (app.selection = [{ kind: "link", id: l.id }])}>
          {l.label || l.type}
        </button>
      </div>
    {:else}
      <p class="muted">Select another node too and press <kbd>L</kbd> to link.</p>
    {/each}

    <h3>Evidence ({entCards.length})</h3>
    <div class="thumbs">
      {#each entCards as c (c.id)}
        <div class="thumb">
          {#if c.kind === "photo"}
            <button class="ghost img" onclick={() => (app.viewerCard = c.id)}><img src={fileUrl(c.path)} alt="" /></button>
          {:else}
            <button class="ghost note" onclick={() => (app.selection = [{ kind: "card", id: c.id }])}>{c.text}</button>
          {/if}
          <button class="ghost unlink" title="Unlink" onclick={() => act(() => api.cardLink(c.id, entity.id, false), "Unlinked")}>×</button>
        </div>
      {:else}
        <p class="muted">Drag a photo or note from the right panel onto this node.</p>
      {/each}
    </div>

    <h3>Sources</h3>
    {#each sources as s (s.id)}
      <div class="src"><span>{s.tool}</span>{#if s.detail}<span class="muted">{s.detail}</span>{/if}<span class="muted mono">{s.created_utc.replace("T", " ").replace("Z", "")}</span></div>
    {/each}
  {:else if link && lf}
    <h3>Link <span class="muted">#{link.id}</span></h3>
    <div class="ends">
      <button class="ghost text" onclick={() => (app.selection = [{ kind: "entity", id: link.src }])}>{nameOf(link.src)}</button>
      <span class="muted">↓</span>
      <button class="ghost text" onclick={() => (app.selection = [{ kind: "entity", id: link.dst }])}>{nameOf(link.dst)}</button>
    </div>
    <div onkeydown={(e) => onFormKey(e, saveLink)} role="group">
      <label for="l-type">Type</label>
      <input id="l-type" list="ltypes" bind:value={lf.type} />
      <label for="l-label">Label</label>
      <input id="l-label" bind:value={lf.label} placeholder="resolves to" />
      <div class="row">
        <div class="grow">
          <label for="l-dt">Date and time (UTC)</label>
          <input id="l-dt" bind:value={lf.datetime_utc} placeholder="YYYY-MM-DD HH:MM:SS" />
        </div>
        <div style="width:40%">
          <label for="l-conf">Confidence</label>
          <select id="l-conf" bind:value={lf.confidence}>
            {#each CONFIDENCE as c}<option value={c}>{c || "not set"}</option>{/each}
          </select>
        </div>
      </div>
      <div class="row actions">
        <button class="primary" onclick={saveLink}>Save</button>
        <button onclick={reverseLink}>Reverse</button>
        <span class="grow"></span>
        <button class="danger" onclick={() => act(() => api.linkDelete(link.id), "Link deleted")}>Delete</button>
      </div>
    </div>
  {:else if card}
    <h3>{card.kind === "photo" ? "Photo" : "Note"} <span class="muted">#{card.id}</span></h3>
    {#if card.kind === "photo"}
      <button class="ghost img" onclick={() => (app.viewerCard = card.id)}><img class="full" src={fileUrl(card.path)} alt="" /></button>
      <div class="muted mono">sha256 {card.sha256}</div>
    {:else}
      <p class="notetext">{card.text}</p>
    {/if}
    <div class="muted">Captured {card.captured_utc}</div>
    <h3>Linked to</h3>
    {#each card.entities as id}
      <div class="row item">
        <button class="ghost grow text" onclick={() => (app.selection = [{ kind: "entity", id }])}>{nameOf(id)}</button>
        <button class="ghost" title="Unlink" onclick={() => act(() => api.cardLink(card.id, id, false), "Unlinked")}>×</button>
      </div>
    {:else}
      <p class="muted">Not linked. Drag it from the right panel onto a node.</p>
    {/each}
  {:else if selEntities.length > 1}
    <h3>{selEntities.length} nodes selected</h3>
    {#if selEntities.length === 2}
      <button onclick={linkTwo}>Link {nameOf(selEntities[0].id)} → {nameOf(selEntities[1].id)}</button>
      <button onclick={findPath} title="Fewest links between the two, in any direction">Shortest path</button>
      {#if steps.length}
        <div class="steps">
          {#each steps as st (st.node)}
            {#if st.via}<div class="muted small via">{st.via}</div>{/if}
            <button class="ghost text item" onclick={() => pick(st.node)}>{nameOf(st.node)}</button>
          {/each}
        </div>
      {/if}
    {/if}
    <h3>Merge into one</h3>
    <p class="muted">Links, evidence and sources move to the node you keep. The others are deleted.</p>
    {#each selEntities as e (e.id)}
      <label class="radio">
        <input type="radio" name="keep" value={e.id} bind:group={keep} />
        <span class="dot" style="border-color:{typeColor(e.type)}"></span>
        {e.value} <span class="muted">{e.type}</span>
      </label>
    {/each}
    <button class="primary" style="margin-top:8px" onclick={merge}>Merge {selEntities.length} nodes</button>
  {:else}
    <h3>Case</h3>
    <label for="c-title">Title</label>
    <input id="c-title" bind:value={cTitle} onblur={saveCase} />
    <label for="c-q">Question</label>
    <textarea id="c-q" bind:value={cQuestion} onblur={saveCase} placeholder="Who runs the phishing domains that copy bank X?"></textarea>
    <div class="lockrow small">
      {#if app.caseInfo?.locked}
        <span title="Kept as one encrypted file; saved every minute and when it closes">🔒 Locked</span>
        <button class="ghost small" onclick={() => act(() => api.caseSave(), "Saved")}>Save now</button>
        <button class="ghost small muted" onclick={unlockCase}>Remove lock…</button>
      {:else}
        <span class="muted">Not locked</span>
        <button class="ghost small" title="Keep this case as one encrypted file, opened with a passphrase" onclick={lockCase}>Lock this case…</button>
      {/if}
    </div>

    <h3>On the board</h3>
    {#each counts as [t, n]}
      <button class="ghost item legend" class:off={app.filter.hidden.includes(t)} title="Show or hide {t}" onclick={() => toggleType(t)}>
        <span class="dot" style="border-color:{typeColor(t)}"></span><span class="grow">{t}</span><span>{n}</span>
      </button>
    {:else}
      <p class="muted">Nothing yet.</p>
    {/each}

    {#if shown.links.length}
      <h3>Most connected</h3>
      {#each topLinked as r (r.id)}
        <button class="ghost item" onclick={() => pick(r.id)}><span class="grow text">{nameOf(r.id)}</span><span class="muted">{r.score}</span></button>
      {/each}

      <h3 title="Nodes that many shortest paths pass through: the shared server, the middleman">Brokers</h3>
      {#if big && !brokersAsked}
        <button onclick={() => (brokersAsked = true)}>Work out (large graph: a few seconds)</button>
      {:else}
        {#each topBrokers as r (r.id)}
          <button class="ghost item" onclick={() => pick(r.id)}><span class="grow text">{nameOf(r.id)}</span><span class="muted">{r.score}</span></button>
        {:else}
          <p class="muted">None: nothing joins separate parts.</p>
        {/each}
      {/if}

      <h3>Groups ({parts.length})</h3>
      {#each parts.slice(0, 8) as part, i (part[0])}
        <button class="ghost item" class:cur={app.highlight?.kind === "group" && app.highlight.nodes[0] === part[0]} onclick={() => showGroup(i)}>
          <span class="grow text">Group {i + 1}: {nameOf(part.reduce((b, id) => ((degree.get(id) ?? 0) > (degree.get(b) ?? 0) ? id : b), part[0]))} …</span><span class="muted">{part.length}</span>
        </button>
      {/each}
      {#if parts.length > 8}<p class="muted">and {parts.length - 8} smaller</p>{/if}
    {/if}

    <h3>Keys</h3>
    <div class="keys">
      <kbd>A</kbd> add node · <kbd>L</kbd> link two selected · <kbd>Del</kbd> delete<br />
      <kbd>F</kbd> fit · <kbd>M</kbd> map · <kbd>N</kbd> new note · <kbd>Ctrl</kbd>+<kbd>V</kbd> paste photo or text<br />
      Shift+click or Shift+drag to select many. Drag a photo or note onto a node to link it.
    </div>
  {/if}

  <datalist id="types">{#each ENTITY_TYPES as t}<option value={t}></option>{/each}</datalist>
  <datalist id="ltypes">{#each LINK_TYPES as t}<option value={t}></option>{/each}</datalist>
</div>

{#if showLibrary}
  <ToolLibrary onclose={() => { showLibrary = false; loadTools(); }} onadded={loadTools} />
{/if}

<style>
  .lp { padding: 8px 12px 24px; }
  .search { margin-bottom: 4px; }
  .found { border: 1px solid var(--line); background: #fff; border-radius: 4px; margin-bottom: 8px; }
  .item { width: 100%; text-align: left; display: flex; gap: 6px; align-items: center; }
  .text { text-align: left; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .small { font-size: 11px; }
  .ends { display: flex; flex-direction: column; align-items: flex-start; }
  .ends .text { max-width: 100%; }
  .dot { width: 10px; height: 10px; border-radius: 50%; border: 2px solid; display: inline-block; flex: none; }
  .attr { margin-bottom: 4px; }
  .actions { margin-top: 10px; }
  .thumbs { display: flex; flex-wrap: wrap; gap: 6px; }
  .thumb { position: relative; }
  .thumb img { height: 64px; display: block; border: 1px solid var(--line); }
  .img { padding: 0; }
  .note {
    width: 110px; height: 64px; background: var(--note); font-size: 11px; text-align: left;
    overflow: hidden; padding: 4px; border: 1px solid #e5d98a; white-space: pre-wrap;
  }
  .unlink { position: absolute; top: -6px; right: -6px; padding: 0 5px; background: #fff; border: 1px solid var(--line); }
  .src { font-size: 12px; margin-bottom: 3px; display: flex; flex-wrap: wrap; gap: 0 6px; }
  .full { max-width: 100%; border: 1px solid var(--line); }
  .notetext { white-space: pre-wrap; background: var(--note); padding: 8px; border-radius: 4px; }
  .radio { display: flex; gap: 6px; align-items: center; color: var(--text); font-size: 13px; margin: 4px 0; }
  .radio input { width: auto; }
  .keys { line-height: 2; color: var(--muted); }
  .tools { display: flex; flex-wrap: wrap; gap: 4px; }
  .who { font-weight: 600; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; margin: -2px 0 4px; }
  .who .muted { font-weight: 400; margin-right: 4px; }
  .who .dot { display: inline-block; width: 9px; height: 9px; border: 2px solid; border-radius: 50%; margin-right: 6px; vertical-align: -1px; }
  .open { display: flex; flex-direction: column; align-items: flex-start; }
  .open button { max-width: 100%; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; color: #1e5fd2; padding: 2px 4px; }
  .lockrow { display: flex; align-items: center; gap: 6px; margin-top: 6px; flex-wrap: wrap; }
  .orow { display: flex; align-items: center; max-width: 100%; min-width: 0; }
  .open .orow button.muted { color: var(--muted); flex: none; font-size: 11px; }
  .legend { padding: 1px 2px; font-size: 13px; }
  .legend.off { opacity: 0.4; text-decoration: line-through; }
  .steps { margin-top: 8px; border-left: 3px solid #d23030; padding-left: 6px; }
  .via { padding-left: 8px; }
  .cur { font-weight: 600; }
  .tools .mine { border-style: dashed; }
  .tools .capture { border-color: #1e5fd2; color: #1e5fd2; }
  .tools .broken { color: #b3261e; border-color: #b3261e; }
</style>
