<script lang="ts">
  import { onMount, untrack } from "svelte";
  import cytoscape, { type Core, type ElementDefinition, type NodeSingular } from "cytoscape";
  import { api, fileUrl, typeColor, guessType, ENTITY_TYPES, type Position } from "./api";
  import { app, act, ask, plural, toast, undoRedo, entityById, cardById, nameOf, type Sel } from "./state.svelte";
  import ExportDialog from "./ExportDialog.svelte";
  import ReportDialog from "./ReportDialog.svelte";
  import { visible, filterActive, NO_FILTER } from "./analysis";
  let filtering = $state(false);
  const typesOnBoard = $derived([...new Set(app.graph.entities.map((e) => e.type))].sort());
  const shown = $derived(visible(app.graph, app.filter));
  let exporting = $state(false);
  let reporting = $state(false);

  let box: HTMLDivElement = $state()!;
  let cy: Core;
  let syncing = false;
  /** Until the user pans or zooms, keep the whole graph in view. */
  let userMoved = false;
  let lastCase = "";
  let fitted = false;

  // New node form (opens on double-click or the toolbar button)
  let form = $state<{ x: number; y: number; sx: number; sy: number } | null>(null);
  let fType = $state("Domain");
  let fValue = $state("");
  /** Once the user picks a type by hand, stop guessing it from the value. */
  let fTypeTouched = $state(false);
  let valueInput = $state<HTMLInputElement>();

  let hover = $state<{ sel: Sel; x: number; y: number } | null>(null);
  let layoutName = $state("cose");
  let dropHint = $state(false);

  const truncate = (s: string, n: number) => (s.length > n ? s.slice(0, n - 1) + "…" : s);

  function elements(): ElementDefinition[] {
    const els: ElementDefinition[] = [];
    const g = app.graph;
    for (const e of g.entities) {
      els.push({
        group: "nodes",
        data: { id: `e${e.id}`, label: truncate(e.label || e.value, 40), color: typeColor(e.type), type: e.type },
        position: { x: e.x ?? 0, y: e.y ?? 0 },
        classes: "entity" + (e.confidence === "low" ? " low" : ""),
      });
    }
    for (const l of g.links) {
      els.push({
        group: "edges",
        data: { id: `l${l.id}`, source: `e${l.src}`, target: `e${l.dst}`, label: l.label || "" },
        classes: "link",
      });
    }
    for (const c of g.cards) {
      if (!c.entities.length) continue; // cards appear on the graph once linked
      els.push({
        group: "nodes",
        data: {
          id: `c${c.id}`,
          label: c.kind === "note" ? truncate(c.text, 90) : "",
          image: c.kind === "photo" ? fileUrl(c.path) : "none",
        },
        position: { x: c.x ?? 0, y: c.y ?? 0 },
        classes: `card ${c.kind}`,
      });
      for (const eid of c.entities) {
        els.push({ group: "edges", data: { id: `cl${c.id}-${eid}`, source: `c${c.id}`, target: `e${eid}` }, classes: "pin" });
      }
    }
    return els;
  }

  /** Rebuild the graph from the store, keeping the camera and the selection. */
  function sync() {
    if (!cy) return;
    syncing = true;
    const pan = { ...cy.pan() };
    const zoom = cy.zoom();
    cy.batch(() => {
      cy.elements().remove();
      cy.add(elements());
    });
    const placedNow = placeMissing();
    for (const s of app.selection) cy.getElementById(idOf(s)).select();
    const slug = app.caseInfo?.slug ?? "";
    if (slug !== lastCase) {
      lastCase = slug; userMoved = false; fitted = false;
      app.filter = { ...NO_FILTER }; app.highlight = null;
    }
    applyView();
    // Fit once when a case's graph first appears; after that the camera stays put.
    if (!fitted && app.graph.entities.length && box.clientWidth > 50) { fitView(); fitted = true; }
    else {
      cy.viewport({ zoom, pan });
      // Nodes a tool just added may land outside the view: show them.
      const ext = cy.extent();
      const out = placedNow.some((p) => p.x < ext.x1 || p.x > ext.x2 || p.y < ext.y1 || p.y > ext.y2);
      if (out) fitView();
    }
    syncing = false;
  }

  /** Hide what the filter leaves out; fade all but the highlighted path or group. */
  function applyView() {
    if (!cy) return;
    const v = visible(app.graph, app.filter);
    const ents = new Set(v.entities.map((e) => `e${e.id}`));
    const links = new Set(v.links.map((l) => `l${l.id}`));
    const cards = new Set(v.cards.map((c) => `c${c.id}`));
    const hl = app.highlight;
    const hn = new Set(hl?.nodes.map((n) => `e${n}`) ?? []);
    const hlk = new Set(hl?.links.map((n) => `l${n}`) ?? []);
    cy.batch(() => {
      cy.elements().forEach((el) => {
        const id = el.id();
        const out = id.startsWith("cl")
          ? !cards.has(el.data("source")) || !ents.has(el.data("target"))
          : id[0] === "e" ? !ents.has(id) : id[0] === "l" ? !links.has(id) : !cards.has(id);
        el.toggleClass("hidden", out);
        // A path is drawn in red; a group keeps its colours and the rest fades.
        el.toggleClass("hl", hl?.kind === "path" && (hn.has(id) || hlk.has(id)));
        el.toggleClass("faded", !!hl && !hn.has(id) && !hlk.has(id));
      });
    });
  }
  $effect(() => {
    void JSON.stringify(app.filter);
    const hl = app.highlight;
    if (!cy) return;
    untrack(() => {
      applyView();
      if (hl?.nodes.length) {
        userMoved = true;
        const eles = cy.nodes().filter((n) => hl.nodes.includes(Number(n.id().slice(1))) && n.hasClass("entity"));
        // One node (or two close ones) would fill the screen: centre instead, at a readable zoom.
        const bb = eles.boundingBox();
        if (eles.length && bb.w < 200 && bb.h < 200) cy.animate({ center: { eles }, zoom: Math.max(cy.zoom(), 1) }, { duration: 300 });
        else cy.animate({ fit: { eles, padding: 70 } }, { duration: 300 });
      }
    });
  });
  function toggleType(t: string) {
    const h = app.filter.hidden;
    app.filter.hidden = h.includes(t) ? h.filter((x) => x !== t) : [...h, t];
  }

  /** Nodes with no saved position: new entities around the centre, cards next to their first node. */
  function placeMissing() {
    const moved: Position[] = [];
    const ext = cy.extent();
    const centre = { x: (ext.x1 + ext.x2) / 2, y: (ext.y1 + ext.y2) / 2 };
    // New nodes (often a tool's results) go in rings around the placed node they link to.
    const placed = (id: number) => { const e = entityById(id); return e && e.x !== null && e.y !== null ? e : undefined; };
    const groups = new Map<number, number[]>(); // anchor id (0 = none) -> new node ids
    for (const e of app.graph.entities) {
      if (e.x !== null && e.y !== null) continue;
      const l = app.graph.links.find((l) => (l.src === e.id && placed(l.dst)) || (l.dst === e.id && placed(l.src)));
      const anchor = l ? (l.src === e.id ? l.dst : l.src) : 0;
      groups.set(anchor, [...(groups.get(anchor) ?? []), e.id]);
    }
    const taken = () => app.graph.entities.filter((o) => o.x !== null && o.y !== null) as { x: number; y: number }[];
    for (const [anchor, ids] of groups) {
      const a = anchor ? placed(anchor)! : undefined;
      const c = a ? { x: a.x!, y: a.y! } : centre;
      // Face away from the nodes already around the anchor.
      let away = 0;
      if (a) {
        const nb = app.graph.links
          .filter((l) => l.src === anchor || l.dst === anchor)
          .map((l) => placed(l.src === anchor ? l.dst : l.src))
          .filter((n): n is NonNullable<typeof n> => !!n);
        if (nb.length) {
          const mx = nb.reduce((t, n) => t + n.x!, 0) / nb.length, my = nb.reduce((t, n) => t + n.y!, 0) / nb.length;
          if (Math.hypot(c.x - mx, c.y - my) > 1) away = Math.atan2(c.y - my, c.x - mx);
        }
      }
      // Candidate spots: a fan facing away (few results), then rings of 12, 18, 24, …
      // A spot within 70px of any node is skipped, so results never cover other nodes.
      const near = (p: { x: number; y: number }) => taken().some((o) => Math.hypot(o.x - p.x, o.y - p.y) < 70);
      function* spots() {
        if (a && ids.length <= 5) {
          for (let k = 0; k < ids.length; k++) {
            const ang = away + (k - (ids.length - 1) / 2) * 0.6;
            yield { x: c.x + Math.cos(ang) * 150, y: c.y + Math.sin(ang) * 150 };
          }
        }
        for (let ring = 0; ring < 60; ring++) {
          const n = 12 + ring * 6, r = 150 + ring * 80;
          for (let k = 0; k < n; k++) {
            const ang = away + (k / n) * Math.PI * 2 + ring * 0.3;
            yield { x: c.x + Math.cos(ang) * r, y: c.y + Math.sin(ang) * r };
          }
        }
      }
      const gen = spots();
      ids.forEach((id) => {
        let p = gen.next().value ?? centre;
        for (let guard = 0; near(p) && guard < 20000; guard++) { const n = gen.next(); if (n.done) break; p = n.value; }
        cy.getElementById(`e${id}`).position(p);
        moved.push({ kind: "entity", id, ...p });
        const e = entityById(id);
        if (e) { e.x = p.x; e.y = p.y; } // later groups can anchor on this one
      });
    }
    for (const c of app.graph.cards) {
      if (!c.entities.length || (c.x !== null && c.y !== null)) continue;
      const anchor = cy.getElementById(`e${c.entities[0]}`);
      const siblings = app.graph.cards.filter((o) => o.entities.includes(c.entities[0])).indexOf(c);
      // Put the card on the side of the node that faces away from its neighbours.
      const a = anchor.position();
      const nb = anchor.neighborhood("node.entity").nodes();
      let away = -0.38; // up-right by default
      if (nb.length) {
        const cx = nb.toArray().reduce((t: number, n) => t + (n as NodeSingular).position("x"), 0) / nb.length;
        const cyy = nb.toArray().reduce((t: number, n) => t + (n as NodeSingular).position("y"), 0) / nb.length;
        // Neighbours all around (centroid on the node itself): keep the default side.
        if (Math.hypot(a.x - cx, a.y - cyy) > 20) away = Math.atan2(a.y - cyy, a.x - cx);
      }
      // First free spot, turning away from the neighbours, then further out.
      const others = cy.nodes().filter((n) => n.id() !== `c${c.id}`).toArray().map((n) => ({ ...(n as NodeSingular).position() }));
      let p = { x: a.x + Math.cos(away) * 140, y: a.y + Math.sin(away) * 120 + siblings * 85 };
      search: for (let r = 140; r < 1200; r += 70) {
        for (let k = 0; k < 16; k++) {
          const ang = away + (k % 2 ? 1 : -1) * Math.ceil(k / 2) * (Math.PI / 8);
          const q = { x: a.x + Math.cos(ang) * r, y: a.y + Math.sin(ang) * r * 0.85 };
          if (others.every((o) => Math.abs(o.x - q.x) > 95 || Math.abs(o.y - q.y) > 70)) { p = q; break search; }
        }
      }
      cy.getElementById(`c${c.id}`).position(p);
      moved.push({ kind: "card", id: c.id, ...p });
    }
    if (moved.length) {
      for (const m of moved) {
        const t = m.kind === "entity" ? entityById(m.id) : cardById(m.id);
        if (t) { t.x = m.x; t.y = m.y; }
      }
      api.savePositions(moved);
    }
    return moved;
  }

  /** Fit everything in view, but never zoom in past 1.4x (a small graph would fill the screen). */
  function fitView() {
    cy.fit(undefined, 40);
    if (cy.zoom() > 1.4) cy.zoom({ level: 1.4, renderedPosition: { x: cy.width() / 2, y: cy.height() / 2 } });
    if (cy.zoom() >= 1.4) cy.center();
  }

  const idOf = (s: Sel) => (s.kind === "entity" ? `e${s.id}` : s.kind === "link" ? `l${s.id}` : `c${s.id}`);
  function selOf(id: string): Sel | null {
    if (id.startsWith("cl")) return null;
    const n = Number(id.slice(1));
    return id[0] === "e" ? { kind: "entity", id: n } : id[0] === "l" ? { kind: "link", id: n } : { kind: "card", id: n };
  }

  function savePositionsOf(nodes: cytoscape.NodeCollection) {
    const ps: Position[] = [];
    nodes.forEach((n) => {
      const s = selOf(n.id());
      if (!s || s.kind === "link") return;
      const p = n.position();
      ps.push({ kind: s.kind, id: s.id, x: p.x, y: p.y });
      const t = s.kind === "entity" ? entityById(s.id) : cardById(s.id);
      if (t) { t.x = p.x; t.y = p.y; }
    });
    if (ps.length) api.savePositions(ps, true);
  }

  export function openForm(rendered?: { x: number; y: number }) {
    const r = rendered ?? { x: box.clientWidth / 2, y: box.clientHeight / 2 };
    const pan = cy.pan(), z = cy.zoom();
    form = { sx: r.x, sy: r.y, x: (r.x - pan.x) / z, y: (r.y - pan.y) / z };
    fValue = "";
    fType = "Domain";
    fTypeTouched = false;
    setTimeout(() => valueInput?.focus(), 0);
  }

  async function submitForm() {
    if (!form) return;
    const f = form;
    const e = await act(() => api.entityUpsert({ type: fType, value: fValue, x: f.x, y: f.y }));
    if (e) {
      form = null;
      app.selection = [{ kind: "entity", id: e.id }];
    }
  }

  export async function linkSelected() {
    const ents = app.selection.filter((s) => s.kind === "entity");
    if (ents.length !== 2) return toast("Select exactly two nodes: first the source, then the target", true);
    const l = await act(() => api.linkUpsert({ src: ents[0].id, dst: ents[1].id, type: "Relationship" }), "Link created");
    if (l) app.selection = [{ kind: "link", id: l.id }];
  }

  export async function deleteSelected() {
    if (!app.selection.length) return;
    const n = app.selection.length;
    if (n > 1 && !(await ask(`Delete ${n} selected items?`))) return;
    if (n === 1 && app.selection[0].kind === "entity") {
      const id = app.selection[0].id;
      const links = app.graph.links.filter((l) => l.src === id || l.dst === id).length;
      const ev = app.graph.cards.filter((c) => c.entities.includes(id)).length;
      if ((links || ev) && !(await ask(`Delete ${nameOf(id)}? It has ${plural(links, "link")} and ${plural(ev, "photo or note")} linked to it.`))) return;
    }
    if (n > 1) await api.groupBegin(`Delete ${n} items`);
    await act(async () => {
      try {
      for (const s of app.selection) {
        if (s.kind === "entity") await api.entityDelete(s.id);
        else if (s.kind === "link") await api.linkDelete(s.id);
        else {
          // On the graph, deleting a card only unpins it. Delete it for good in the right panel.
          const c = cardById(s.id);
          for (const eid of c?.entities ?? []) await api.cardLink(s.id, eid, false);
        }
      }
      } finally {
        if (n > 1) await api.groupEnd();
      }
    }, "Deleted (Ctrl+Z brings it back)");
    app.selection = [];
  }

  function runLayout() {
    const nodes = cy.nodes(".entity");
    const lay = cy.elements().not(".card, .pin").layout({
      name: layoutName,
      animate: false,
      fit: false,
      padding: 40,
      nodeDimensionsIncludeLabels: true,
      // Leave room for the photo and note cards that sit next to nodes.
      idealEdgeLength: () => 170,
      nodeRepulsion: () => 400000,
      nodeOverlap: 40,
      spacingFactor: layoutName === "cose" ? undefined : 1.6,
    } as cytoscape.LayoutOptions);
    lay.one("layoutstop", () => {
      // Cards follow their node.
      app.graph.cards.forEach((c) => { c.x = null; c.y = null; });
      savePositionsOf(nodes);
      sync();
      fitView();
    });
    lay.run();
  }

  /** Node under a point given in window coordinates, or null. */
  function entityAt(clientX: number, clientY: number): number | null {
    const rect = box.getBoundingClientRect();
    const x = clientX - rect.left, y = clientY - rect.top;
    if (x < 0 || y < 0 || x > rect.width || y > rect.height) return null;
    const hit = cy.nodes(".entity").filter((n) => {
      const b = n.renderedBoundingBox({ includeLabels: true });
      return x >= b.x1 - 6 && x <= b.x2 + 6 && y >= b.y1 - 6 && y <= b.y2 + 6;
    });
    return hit.length ? Number(hit[0].id().slice(1)) : null;
  }

  // A photo or note dragged from the right panel (see RightPanel.pointerDown).
  async function onCardDrop(ev: Event) {
    const { id, x, y } = (ev as CustomEvent<{ id: number; x: number; y: number }>).detail;
    const rect = box.getBoundingClientRect();
    if (x < rect.left || x > rect.right || y < rect.top || y > rect.bottom) return;
    const eid = entityAt(x, y);
    if (eid === null) return toast("Drop it on a node to link it", true);
    await act(() => api.cardLink(id, eid, true), `Linked to ${nameOf(eid)}`);
  }
  $effect(() => {
    const d = app.dragCard;
    dropHint = !!d && !!box && (() => {
      const r = box.getBoundingClientRect();
      return d.x >= r.left && d.x <= r.right && d.y >= r.top && d.y <= r.bottom;
    })();
  });


  /** Centre the view on a node picked from the search list. */
  function onFocus(ev: Event) {
    const n = cy?.getElementById(`e${(ev as CustomEvent<number>).detail}`);
    if (!n || n.empty()) return;
    userMoved = true;
    cy.animate({ center: { eles: n }, zoom: Math.max(cy.zoom(), 1) }, { duration: 250 });
  }

  function onKey(ev: KeyboardEvent) {
    if (app.ask || app.preview || exporting) return;
    const t = ev.target as HTMLElement;
    if (t && (["INPUT", "TEXTAREA", "SELECT"].includes(t.tagName) || t.isContentEditable)) return;
    if (ev.ctrlKey || ev.metaKey || ev.altKey) return;
    if (ev.key === "m") { app.view = app.view === "map" ? "graph" : "map"; return; }
    if (app.view === "map") return;
    if (ev.key === "Delete" || ev.key === "Backspace") { ev.preventDefault(); deleteSelected(); }
    else if (ev.key === "a") { ev.preventDefault(); openForm(); }
    else if (ev.key === "l") linkSelected();
    else if (ev.key === "f") fitView();
    else if (ev.key === "Escape") { form = null; app.highlight = null; cy.elements().unselect(); }
  }

  onMount(() => {
    cy = cytoscape({
      container: box,
      wheelSensitivity: 0.3,
      minZoom: 0.1,
      maxZoom: 4,
      boxSelectionEnabled: true,
      selectionType: "single",
      style: [
        {
          selector: "node.entity",
          style: {
            "z-index": 10,
            "background-color": "#ffffff",
            "border-width": 2,
            "border-color": "data(color)",
            width: 26,
            height: 26,
            label: "data(label)",
            "font-size": 11,
            color: "#111",
            "text-valign": "bottom",
            "text-margin-y": 4,
            "text-background-color": "#ffffff",
            "text-background-opacity": 0.85,
            "text-background-padding": "1px",
          },
        },
        { selector: "node.entity.low", style: { "border-style": "dashed" } },
        {
          selector: "edge.link",
          style: {
            width: 1.2,
            "line-color": "#888",
            "target-arrow-color": "#888",
            "target-arrow-shape": "triangle",
            "arrow-scale": 0.8,
            "curve-style": "bezier",
            label: "data(label)",
            "font-size": 9,
            color: "#555",
            "text-rotation": "autorotate",
            "text-background-color": "#fff",
            "text-background-opacity": 1,
          },
        },
        {
          selector: "node.photo",
          style: {
            "z-index": 1,
            shape: "rectangle",
            width: 96,
            height: 68,
            "background-color": "#eee",
            "background-image": "data(image)",
            "background-fit": "cover",
            "background-image-crossorigin": "null" as any,
            "border-width": 1,
            "border-color": "#999",
          },
        },
        {
          selector: "node.note",
          style: {
            "z-index": 1,
            shape: "rectangle",
            width: 120,
            height: 64,
            "background-color": "#fff8c5",
            "border-width": 1,
            "border-color": "#d4c56a",
            label: "data(label)",
            "font-size": 9,
            color: "#222",
            "text-wrap": "wrap",
            "text-max-width": "112px",
            "text-valign": "center",
            "text-halign": "center",
          },
        },
        {
          selector: "edge.pin",
          style: { width: 1, "line-color": "#c46b4a", "line-style": "dashed", "curve-style": "straight" },
        },
        { selector: ".hidden", style: { display: "none" } },
        { selector: ".faded", style: { opacity: 0.15 } },
        { selector: "node.entity.hl", style: { "border-color": "#d23030", "border-width": 4, "z-index": 20 } },
        { selector: "edge.hl", style: { "line-color": "#d23030", "target-arrow-color": "#d23030", width: 3, "z-index": 20 } },
        { selector: "node:selected", style: { "border-width": 3, "border-color": "#111", "overlay-opacity": 0 } },
        { selector: "edge:selected", style: { width: 2.5, "line-color": "#111", "target-arrow-color": "#111" } },
      ],
    });

    cy.on("select unselect", () => {
      if (syncing) return;
      const now = new Set(cy.$(":selected").map((el) => el.id()));
      // Keep the click order: old ones that are still selected, then new ones.
      const kept = app.selection.filter((s) => now.has(idOf(s)));
      const keptIds = new Set(kept.map(idOf));
      const added = [...now].filter((id) => !keptIds.has(id)).map(selOf).filter((s): s is Sel => !!s);
      app.selection = [...kept, ...added];
    });
    cy.on("dbltap", (ev) => {
      if (ev.target === cy) openForm(ev.renderedPosition);
      else if (ev.target.hasClass?.("photo")) app.viewerCard = Number(ev.target.id().slice(1));
    });
    cy.on("tap", (ev) => { if (ev.target === cy) form = null; });
    cy.on("dragfree", "node", (ev) => {
      const sel = cy.$("node:selected");
      savePositionsOf(sel.contains(ev.target) ? sel : ev.target);
    });
    cy.on("mouseover", "node, edge.link", (ev) => {
      const s = selOf(ev.target.id());
      if (!s) return;
      const p = ev.renderedPosition ?? (ev.target as NodeSingular).renderedPosition();
      hover = { sel: s, x: p.x, y: p.y };
    });
    cy.on("mouseout", "node, edge", () => (hover = null));
    cy.on("pan zoom drag", () => (hover = null));

    sync();
    if (app.graph.entities.length) fitView();
    window.addEventListener("keydown", onKey);
    window.addEventListener("mnemo-card-drop", onCardDrop);
    window.addEventListener("mnemo-focus", onFocus);
    // Tiling window managers (Hyprland, Sway, i3) resize the window after it opens:
    // fit the graph once the panel has its real size.
    const touched = () => (userMoved = true);
    box.addEventListener("wheel", touched, { passive: true });
    box.addEventListener("pointerdown", touched);
    const ro = new ResizeObserver(() => {
      cy.resize();
      if (!userMoved && box.clientWidth > 50 && app.graph.entities.length) fitView();
    });
    ro.observe(box);
    return () => {
      window.removeEventListener("keydown", onKey);
      window.removeEventListener("mnemo-card-drop", onCardDrop);
      window.removeEventListener("mnemo-focus", onFocus);
      ro.disconnect();
      cy.destroy();
    };
  });

  // Re-sync whenever the graph data or the selection changes from outside.
  $effect(() => {
    void app.graph;
    untrack(() => { if (cy) sync(); });
  });
  $effect(() => {
    const want = new Set(app.selection.map(idOf));
    if (!cy) return;
    untrack(() => applySelection(want));
  });
  function applySelection(want: Set<string>) {
    syncing = true;
    cy.elements().forEach((el) => {
      if (want.has(el.id()) && !el.selected()) el.select();
      else if (!want.has(el.id()) && el.selected()) el.unselect();
    });
    syncing = false;
  }

  const hoverEntity = $derived(hover?.sel.kind === "entity" ? entityById(hover.sel.id) : undefined);
  const hoverLink = $derived(hover?.sel.kind === "link" ? app.graph.links.find((l) => l.id === hover!.sel.id) : undefined);
  const hoverCard = $derived(hover?.sel.kind === "card" ? cardById(hover.sel.id) : undefined);
  const hoverCards = $derived(hoverEntity ? app.graph.cards.filter((c) => c.entities.includes(hoverEntity.id)) : []);
  const hoverDegree = $derived(hoverEntity ? app.graph.links.filter((l) => l.src === hoverEntity.id || l.dst === hoverEntity.id).length : 0);
</script>

<div class="wrap">
  <div class="toolbar">
    <button onclick={() => openForm()} title="Add node (A, or double-click the graph)">Add node</button>
    <button onclick={linkSelected} title="Link two selected nodes, first → second (L)">Link</button>
    <button onclick={deleteSelected} title="Delete selected (Del)">Delete</button>
    <button onclick={() => undoRedo()} disabled={!app.undo.undo} title={app.undo.undo ? `Undo: ${app.undo.undo} (Ctrl+Z)` : "Nothing to undo"}>Undo</button>
    <button onclick={() => undoRedo(true)} disabled={!app.undo.redo} title={app.undo.redo ? `Redo: ${app.undo.redo} (Ctrl+Shift+Z)` : "Nothing to redo"}>Redo</button>
    <span class="sep"></span>
    <button onclick={() => (app.view = "map")} title="Nodes and photos with a place, on a map (M)">Map</button>
    <select bind:value={layoutName} style="width:auto">
      <option value="cose">Force</option>
      <option value="breadthfirst">Tree</option>
      <option value="concentric">Concentric</option>
      <option value="circle">Circle</option>
      <option value="grid">Grid</option>
    </select>
    <button onclick={runLayout}>Arrange</button>
    <button onclick={() => fitView()} title="Fit (F)">Fit</button>
    <span class="sep"></span>
    <button onclick={() => (filtering = !filtering)} class:on={filterActive(app.filter)} title="Show only some types, confidence or dates">Filter{filterActive(app.filter) ? " •" : ""}</button>
    <span class="sep"></span>
    <button onclick={() => (exporting = true)} disabled={!app.graph.entities.length} title="PNG, SVG, CSV, Constellation">Export</button>
    <button onclick={() => (reporting = true)} disabled={!app.graph.entities.length} title="One page with findings, nodes, evidence, timeline and sources">Report</button>
  </div>
  {#if filtering}
    <div class="filterbar">
      <div class="chips">
        {#each typesOnBoard as t (t)}
          <button class="chip" class:off={app.filter.hidden.includes(t)} style="border-color:{typeColor(t)}" onclick={() => toggleType(t)} title="Show or hide {t}">{t}</button>
        {/each}
      </div>
      <div class="frow">
        <select bind:value={app.filter.confidence} style="width:auto" title="Confidence of nodes and links">
          <option value="">Any confidence</option>
          <option value="notlow">Hide low</option>
          <option value="high">High only</option>
        </select>
        <label class="muted">Added from <input type="date" bind:value={app.filter.from} /></label>
        <label class="muted">to <input type="date" bind:value={app.filter.to} /></label>
        <button class="ghost" onclick={() => (app.filter = { ...NO_FILTER })} disabled={!filterActive(app.filter)}>Clear</button>
        <span class="muted count">{shown.entities.length} of {app.graph.entities.length} nodes</span>
      </div>
    </div>
  {/if}
  {#if app.highlight}
    <div class="hlbar">
      <span class="grow">{app.highlight.label}</span>
      <button class="ghost" onclick={() => (app.highlight = null)} title="Esc">Clear</button>
    </div>
  {/if}
  {#if exporting && cy}<ExportDialog {cy} onclose={() => (exporting = false)} />{/if}
  {#if reporting && cy}<ReportDialog {cy} onclose={() => (reporting = false)} />{/if}

  <div class="stage">
  <div
    class="cy"
    class:drop={dropHint}
    bind:this={box}
    role="application"
    onpointerleave={() => (hover = null)}
  ></div>

  {#if !app.graph.entities.length}
    <div class="empty muted">
      Double-click the graph or press <kbd>A</kbd> to add the first node.<br />
      Paste a screenshot with <kbd>Ctrl</kbd>+<kbd>V</kbd>; it lands in the right panel.
    </div>
  {/if}

  {#if form}
    <form
      class="nodeform"
      style="left:{Math.min(form.sx, box.clientWidth - 260)}px; top:{Math.min(form.sy, box.clientHeight - 120)}px"
      onsubmit={(e) => { e.preventDefault(); submitForm(); }}
    >
      <div class="row">
        <select bind:value={fType} style="width:120px" onchange={() => (fTypeTouched = true)}>
          {#each ENTITY_TYPES as t}<option>{t}</option>{/each}
        </select>
        <input
          bind:this={valueInput}
          bind:value={fValue}
          placeholder="example.org"
          oninput={() => { if (!fTypeTouched) fType = guessType(fValue) ?? fType; }}
        />
      </div>
      <div class="row" style="margin-top:6px; justify-content:flex-end">
        <button type="button" class="ghost" onclick={() => (form = null)}>Cancel</button>
        <button type="submit" class="primary">Add node</button>
      </div>
    </form>
  {/if}

  {#if hover && !app.ask && !app.dragCard && (hoverEntity || hoverLink || hoverCard)}
    <div class="hover" style="left:{hover.x + 16}px; top:{hover.y + 12}px">
      {#if hoverEntity}
        <div class="htype" style="color:{typeColor(hoverEntity.type)}">{hoverEntity.type}</div>
        <div class="hval">{hoverEntity.value}</div>
        {#if hoverEntity.label}<div>{hoverEntity.label}</div>{/if}
        <div class="muted">
          {plural(hoverDegree, "link")}{hoverEntity.confidence ? ` · confidence ${hoverEntity.confidence}` : ""} · added {hoverEntity.created_utc}
        </div>
        {#each Object.entries(hoverEntity.attrs) as [k, v]}
          <div><span class="muted">{k}:</span> {v}</div>
        {/each}
        {#if hoverEntity.notes}<div class="hnotes">{hoverEntity.notes}</div>{/if}
        {#if hoverCards.length}
          <div class="hcards">
            {#each hoverCards as c (c.id)}
              {#if c.kind === "photo"}<img src={fileUrl(c.path)} alt="" />
              {:else}<div class="hnote">{truncate(c.text, 120)}</div>{/if}
            {/each}
          </div>
        {/if}
      {:else if hoverLink}
        <div class="htype">{hoverLink.type}</div>
        <div>{nameOf(hoverLink.src)} → {nameOf(hoverLink.dst)}</div>
        {#if hoverLink.label}<div>{hoverLink.label}</div>{/if}
        {#if hoverLink.datetime_utc}<div class="muted">{hoverLink.datetime_utc}</div>{/if}
      {:else if hoverCard}
        {#if hoverCard.kind === "photo"}
          <img class="big" src={fileUrl(hoverCard.path)} alt="" />
          <div class="muted mono">{hoverCard.sha256.slice(0, 16)}… · {hoverCard.captured_utc}</div>
          {#if hoverCard.text}<div>{hoverCard.text}</div>{/if}
        {:else}
          <div class="hnotes">{hoverCard.text}</div>
        {/if}
      {/if}
    </div>
  {/if}
  </div>
</div>

<style>
  .wrap { position: absolute; inset: 0; display: flex; flex-direction: column; }
  .toolbar {
    display: flex; flex-wrap: wrap; white-space: nowrap; gap: 6px; align-items: center; padding: 6px 8px; border-bottom: 1px solid var(--line);
    background: #fff; flex: none;
  }
  .sep { width: 1px; height: 18px; background: var(--line); margin: 0 4px; }
  .stage { flex: 1; min-height: 0; position: relative; }
  .cy { position: absolute; inset: 0; background: #fff; }
  .on { border-color: #111; font-weight: 600; }
  .filterbar { padding: 6px 8px; border-bottom: 1px solid var(--line); background: #fafafa; flex: none; display: flex; flex-direction: column; gap: 6px; }
  .chips { display: flex; flex-wrap: wrap; gap: 4px; }
  .chip { border-width: 2px; padding: 1px 8px; border-radius: 12px; font-size: 12px; }
  .chip.off { opacity: 0.4; text-decoration: line-through; }
  .frow { display: flex; flex-wrap: wrap; gap: 8px; align-items: center; }
  .frow label { display: flex; gap: 4px; align-items: center; margin: 0; }
  .frow input[type="date"] { width: auto; }
  .count { margin-left: auto; white-space: nowrap; }
  .hlbar { display: flex; gap: 8px; align-items: center; padding: 4px 8px; background: #fdecec; border-bottom: 1px solid #f1b9b9; color: #8a1c1c; flex: none; }
  .cy.drop { outline: 2px dashed var(--accent); outline-offset: -4px; }
  .empty { position: absolute; top: 45%; width: 100%; text-align: center; pointer-events: none; line-height: 2; }
  .nodeform {
    position: absolute; z-index: 10; width: 250px; background: #fff; border: 1px solid var(--line-strong);
    border-radius: 6px; padding: 8px;
  }
  .hover {
    position: absolute; z-index: 20; pointer-events: none; max-width: 300px; background: #fff;
    border: 1px solid var(--line-strong); border-radius: 6px; padding: 8px 10px;
    box-shadow: 0 4px 14px rgba(0, 0, 0, 0.08); line-height: 1.5;
  }
  .htype { font-size: 11px; font-weight: 600; text-transform: uppercase; letter-spacing: 0.04em; }
  .hval { font-weight: 600; word-break: break-all; }
  .hnotes { white-space: pre-wrap; margin-top: 4px; border-top: 1px solid var(--line); padding-top: 4px; }
  .hcards { display: flex; flex-wrap: wrap; gap: 4px; margin-top: 6px; }
  .hcards img { height: 54px; border: 1px solid var(--line); }
  .hnote { background: var(--note); padding: 3px 5px; font-size: 11px; max-width: 130px; }
  .big { max-width: 280px; max-height: 200px; display: block; margin-bottom: 4px; }
</style>
