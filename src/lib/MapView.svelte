<script lang="ts">
  // Nodes and photos that have a place, on a world map. Offline by default: the outline
  // comes with the app; street tiles load from openstreetmap.org only when ticked.
  import { onMount, untrack } from "svelte";
  import L from "leaflet";
  import "leaflet/dist/leaflet.css";
  import { feature, mesh } from "topojson-client";
  import type { Topology, GeometryCollection } from "topojson-specification";
  import world from "world-atlas/countries-50m.json";
  import { api, fileUrl, typeColor, type Entity } from "./api";
  import { app, act, toast } from "./state.svelte";
  import { visible } from "./analysis";
  import { placeOf, unwrapGeometry } from "./geo";

  let box = $state<HTMLDivElement>();
  let map: L.Map | null = null;
  let outline: L.LayerGroup | null = null;
  let tiles: L.TileLayer | null = null;
  let marks: L.LayerGroup | null = null;
  let useTiles = $state(false);
  let placing = $state<Entity | null>(null);
  let photoPlaces = $state<{ card: number; lat: number; lon: number }[]>([]);
  let fitted = false;
  let photosRead = $state(false);

  const shown = $derived(visible(app.graph, app.filter));
  const placed = $derived(shown.entities.map((e) => ({ e, p: placeOf(e) })).filter((x) => x.p) as { e: Entity; p: { lat: number; lon: number } }[]);
  const photos = $derived.by(() => {
    const ids = new Set(shown.cards.map((c) => c.id));
    return photoPlaces.filter((p) => ids.has(p.card)).map((p) => ({ ...p, c: shown.cards.find((c) => c.id === p.card)! }));
  });
  const one = $derived(app.selection.length === 1 && app.selection[0].kind === "entity" ? app.graph.entities.find((e) => e.id === app.selection[0].id) ?? null : null);

  async function loadPhotos() {
    try { photoPlaces = await api.photosGps(); } catch { photoPlaces = []; }
    photosRead = true;
  }
  $effect(() => { void app.graph.cards.length; loadPhotos(); });

  onMount(() => {
    map = L.map(box!, { worldCopyJump: true, minZoom: 1, maxZoom: 18, zoomSnap: 0.5, attributionControl: true });
    map.attributionControl.setPrefix("");
    const topo = world as unknown as Topology;
    const countries = topo.objects.countries as GeometryCollection;
    const land = feature(topo, countries);
    for (const f of land.features) unwrapGeometry(f.geometry);
    const borders = mesh(topo, countries, (a, b) => a !== b);
    unwrapGeometry(borders);
    outline = L.layerGroup([
      L.geoJSON(land, { style: { color: "#b9b9b9", weight: 0.5, fillColor: "#ffffff", fillOpacity: 1 }, interactive: false }),
      L.geoJSON(borders, { style: { color: "#c8c8c8", weight: 0.5 }, interactive: false }),
    ]).addTo(map);
    marks = L.layerGroup().addTo(map);
    map.setView([25, 10], 2);
    map.on("click", (ev: L.LeafletMouseEvent) => {
      if (placing) return place(placing, ev.latlng);
      app.selection = [];
    });
    const ro = new ResizeObserver(() => map?.invalidateSize());
    ro.observe(box!);
    return () => { ro.disconnect(); map?.remove(); map = null; };
  });

  $effect(() => {
    if (!map || !outline) return;
    if (useTiles) {
      tiles ??= L.tileLayer("https://tile.openstreetmap.org/{z}/{x}/{y}.png", { maxZoom: 19, attribution: "© OpenStreetMap contributors" });
      outline.remove();
      tiles.addTo(map);
    } else {
      tiles?.remove();
      outline.addTo(map);
    }
  });

  // Redraw markers when the data, the filter or the selection changes.
  $effect(() => {
    const pts = placed, ph = photos, ready = photosRead;
    const sel = new Set(app.selection.filter((s) => s.kind === "entity").map((s) => s.id));
    const selCard = new Set(app.selection.filter((s) => s.kind === "card").map((s) => s.id));
    if (!map || !marks) return;
    untrack(() => {
      marks!.clearLayers();
      const at = new Map(pts.map((x) => [x.e.id, x.p]));
      for (const l of shown.links) {
        const a = at.get(l.src), b = at.get(l.dst);
        if (!a || !b) continue;
        const hot = sel.has(l.src) || sel.has(l.dst);
        L.polyline([[a.lat, a.lon], [b.lat, b.lon]], { color: hot ? "#d23030" : "#777", weight: hot ? 2 : 1, dashArray: "4 4", interactive: false }).addTo(marks!);
      }
      const labels = pts.length <= 40;
      for (const { e, p } of pts) {
        const on = sel.has(e.id);
        const m = L.circleMarker([p.lat, p.lon], { radius: on ? 9 : 7, color: on ? "#000" : typeColor(e.type), weight: on ? 3 : 2, fillColor: "#fff", fillOpacity: 1 });
        m.bindTooltip(`${e.label || e.value} · ${e.type}`, { permanent: labels || on, direction: "right", offset: [8, 0], className: "mlabel" });
        m.on("click", (ev) => { L.DomEvent.stopPropagation(ev); app.selection = [{ kind: "entity", id: e.id }]; });
        m.addTo(marks!);
      }
      for (const { card, lat, lon, c } of ph) {
        const icon = L.divIcon({ className: "mphoto" + (selCard.has(card) ? " on" : ""), html: `<img src="${fileUrl(c.path)}" alt="">`, iconSize: [44, 34], iconAnchor: [22, 34] });
        const m = L.marker([lat, lon], { icon, title: (c.text || "Photo").split("\n")[0] });
        m.on("click", (ev) => { L.DomEvent.stopPropagation(ev); app.selection = [{ kind: "card", id: card }]; });
        m.addTo(marks!);
      }
      if (!fitted && ready && pts.length + ph.length) { fitted = true; fitAll(); }
    });
  });

  function fitAll() {
    const ll = [...placed.map((x) => [x.p.lat, x.p.lon]), ...photos.map((p) => [p.lat, p.lon])] as [number, number][];
    if (!map || !ll.length) return;
    if (ll.length === 1) map.setView(ll[0], 8);
    else map.fitBounds(L.latLngBounds(ll), { padding: [40, 40], maxZoom: 12 });
  }

  async function place(e: Entity, at: L.LatLng) {
    placing = null;
    const lat = Number(at.lat.toFixed(5)), lon = Number(L.Util.wrapNum(at.lng, [-180, 180], true).toFixed(5));
    const attrs = { ...e.attrs };
    for (const k of Object.keys(attrs)) if (["lat", "latitude", "lon", "lng", "long", "longitude"].includes(k.toLowerCase())) delete attrs[k];
    await act(() => api.entityUpsert({ ...e, attrs: { ...attrs, lat: String(lat), lon: String(lon) } }), `${e.label || e.value} placed at ${lat}, ${lon} (Ctrl+Z undoes)`);
  }
  function startPlacing() {
    if (!one) return;
    placing = one;
    toast(`Click the map where ${one.label || one.value} is (Esc cancels)`);
  }
  function onKey(ev: KeyboardEvent) {
    if (ev.key === "Escape" && placing) { placing = null; ev.stopPropagation(); }
  }
</script>

<svelte:window onkeydown={onKey} />

<div class="mv">
  <div class="toolbar">
    <button onclick={() => (app.view = "graph")} title="Back to the graph (M)">Graph</button>
    <button onclick={fitAll} disabled={!placed.length && !photos.length}>Fit</button>
    {#if one}
      <button class:primary={!!placing} onclick={() => (placing ? (placing = null) : startPlacing())}
        title="Set this node's lat and lon fields by clicking the map">
        {placing ? "Click the map…" : placeOf(one) ? `Move ${one.label || one.value}` : `Place ${one.label || one.value}`}
      </button>
    {/if}
    <label class="tiles" title="Street map from openstreetmap.org. Off: nothing leaves this computer.">
      <input type="checkbox" bind:checked={useTiles} /> Street map <span class="muted">(asks openstreetmap.org for the area you look at)</span>
    </label>
    <span class="muted count">{placed.length} of {shown.entities.length} nodes · {photos.length} photo{photos.length === 1 ? "" : "s"}</span>
  </div>
  <div class="map" class:placing={!!placing} bind:this={box}></div>
  {#if !placed.length && !photos.length}
    <div class="empty">
      <strong>Nothing has a place yet.</strong>
      <p>Give a node <em>lat</em> and <em>lon</em> fields, add a Location node such as <span class="mono">41.0082, 28.9784</span>,
        paste a photo that has GPS data, or select a node and press <em>Place</em>.</p>
    </div>
  {/if}
</div>

<style>
  .mv { position: absolute; inset: 0; display: flex; flex-direction: column; background: #fff; z-index: 20; }
  .toolbar { display: flex; flex-wrap: wrap; align-items: center; gap: 6px; padding: 6px 8px; border-bottom: 1px solid var(--line); }
  .tiles { display: flex; gap: 4px; align-items: center; white-space: nowrap; }
  .tiles input { width: auto; }
  .count { margin-left: auto; white-space: nowrap; font-size: 12px; }
  .map { flex: 1; min-height: 0; background: #e9eff5; }
  .map.placing { cursor: crosshair; }
  .map.placing :global(.leaflet-grab) { cursor: crosshair; }
  .empty { position: absolute; top: 70px; left: 50%; transform: translateX(-50%); z-index: 500; background: #fff; border: 1px solid var(--line-strong); border-radius: 6px; padding: 10px 14px; max-width: 420px; }
  .empty p { margin: 4px 0 0; }
  :global(.mlabel) { padding: 0 4px; font-size: 11px; box-shadow: none; border-color: #ccc; }
  :global(.mphoto img) { width: 44px; height: 34px; object-fit: cover; border: 2px solid #fff; outline: 1px solid #888; border-radius: 3px; display: block; }
  :global(.mphoto.on img) { outline: 3px solid #000; }
</style>
