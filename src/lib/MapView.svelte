<script lang="ts">
  // Nodes and photos that have a place, on a world map. Offline by default: coastlines,
  // borders, country and town names come with the app. Street tiles (openstreetmap.org)
  // and online address search only when the user asks.
  import { onMount, untrack } from "svelte";
  import L from "leaflet";
  import "leaflet/dist/leaflet.css";
  import { feature, mesh } from "topojson-client";
  import type { Topology, GeometryCollection } from "topojson-specification";
  import type { Feature, Geometry } from "geojson";
  import world from "world-atlas/countries-50m.json";
  import { api, errText, fileUrl, typeColor, type Entity } from "./api";
  import { app, act, toast } from "./state.svelte";
  import { visible } from "./analysis";
  import { findPlace, unwrapGeometry, type Found } from "./geo";
  import { loadGazetteer, suggest, type Gazetteer } from "./geocode";

  let box = $state<HTMLDivElement>();
  let map: L.Map | null = null;
  let outline: L.LayerGroup | null = null;
  let tiles: L.TileLayer | null = null;
  let marks: L.LayerGroup | null = null;
  let names: L.LayerGroup | null = null;
  let pin: L.Layer | null = null;
  let useTiles = $state(localStorage.getItem("map-tiles") === "1");
  let countryGuess = $state(localStorage.getItem("map-countries") === "1");
  $effect(() => {
    localStorage.setItem("map-tiles", useTiles ? "1" : "0");
    localStorage.setItem("map-countries", countryGuess ? "1" : "0");
  });
  let placing = $state<Entity | null>(null);
  let photoPlaces = $state<{ card: number; lat: number; lon: number }[]>([]);
  let photosRead = $state(false);
  let gz = $state.raw<Gazetteer | null>(null);
  let fitted = false;
  /** Country labels: name, middle, size (for which to show first). */
  let countryNames: { name: string; lat: number; lon: number; area: number }[] = [];

  // Search box.
  type Hit = { label: string; lat: number; lon: number; level: string; online: boolean };
  let q = $state("");
  let hits = $state<Hit[]>([]);
  let listOpen = $state(false);
  let onlineBusy = $state(false);
  let chosen = $state<Hit | null>(null);

  const shown = $derived(visible(app.graph, app.filter));
  const placed = $derived(
    shown.entities.map((e) => ({ e, p: findPlace(e, gz, { countries: countryGuess }) })).filter((x) => x.p) as { e: Entity; p: Found }[],
  );
  const photos = $derived.by(() => {
    const ids = new Set(shown.cards.map((c) => c.id));
    return photoPlaces.filter((p) => ids.has(p.card)).map((p) => ({ ...p, c: shown.cards.find((c) => c.id === p.card)! }));
  });
  const one = $derived(app.selection.length === 1 && app.selection[0].kind === "entity" ? app.graph.entities.find((e) => e.id === app.selection[0].id) ?? null : null);
  const nameOf = (e: Entity) => e.label || e.value;

  async function loadPhotos() {
    try { photoPlaces = await api.photosGps(); } catch { photoPlaces = []; }
    photosRead = true;
  }
  $effect(() => { void app.graph.cards.length; loadPhotos(); });

  /** Middle of a country: centre of its largest piece, and that piece's size. */
  function middle(g: Geometry): { lat: number; lon: number; area: number } | null {
    const polys: number[][][][] = g.type === "Polygon" ? [g.coordinates] : g.type === "MultiPolygon" ? g.coordinates : [];
    let best: { lat: number; lon: number; area: number } | null = null;
    for (const poly of polys) {
      const ring = poly[0];
      let a = 0, cx = 0, cy = 0;
      for (let i = 0, j = ring.length - 1; i < ring.length; j = i++) {
        const f = ring[j][0] * ring[i][1] - ring[i][0] * ring[j][1];
        a += f; cx += (ring[j][0] + ring[i][0]) * f; cy += (ring[j][1] + ring[i][1]) * f;
      }
      if (!a) continue;
      const area = Math.abs(a / 2);
      if (!best || area > best.area) best = { lon: cx / (3 * a), lat: cy / (3 * a), area };
    }
    return best;
  }

  onMount(() => {
    map = L.map(box!, { worldCopyJump: true, minZoom: 2, maxZoom: 18, zoomSnap: 0.5, attributionControl: true });
    map.attributionControl.setPrefix("");
    map.attributionControl.addAttribution("Places: GeoNames (CC BY 4.0) · Borders: Natural Earth");
    const topo = world as unknown as Topology;
    const countries = topo.objects.countries as GeometryCollection;
    const land = feature(topo, countries);
    for (const f of land.features) {
      unwrapGeometry(f.geometry);
      const m = middle(f.geometry);
      const n = (f.properties as { name?: string } | null)?.name;
      if (m && n) countryNames.push({ name: n, ...m });
    }
    countryNames.sort((a, b) => b.area - a.area);
    const borders = mesh(topo, countries, (a, b) => a !== b);
    unwrapGeometry(borders);
    outline = L.layerGroup([
      L.geoJSON(land, { style: { color: "#b4ab9b", weight: 0.6, fillColor: "#f5f2ea", fillOpacity: 1 }, interactive: false }),
      L.geoJSON(borders, { style: { color: "#a59b89", weight: 0.8, dashArray: "3 2" }, interactive: false }),
    ]);
    names = L.layerGroup();
    marks = L.layerGroup().addTo(map);
    map.setView([30, 20], 2);
    map.on("click", (ev: L.LeafletMouseEvent) => {
      listOpen = false;
      if (placing) return place(placing, ev.latlng.lat, ev.latlng.lng, "picked on the map");
      app.selection = [];
    });
    map.on("moveend zoomend", drawNames);
    const ro = new ResizeObserver(() => map?.invalidateSize());
    ro.observe(box!);
    loadGazetteer().then((g) => {
      // Country middles from the outline, keyed by ISO number like the place list.
      for (const f of land.features as Feature[]) {
        const m = middle(f.geometry);
        if (m && f.id != null) g.middles.set(String(f.id).padStart(3, "0"), [m.lat, m.lon]);
      }
      gz = g;
      drawNames();
    });
    return () => { ro.disconnect(); map?.remove(); map = null; };
  });

  $effect(() => {
    const on = useTiles;
    if (!map || !outline || !names) return;
    if (on) {
      tiles ??= L.tileLayer("https://tile.openstreetmap.org/{z}/{x}/{y}.png", { maxZoom: 19, attribution: "© OpenStreetMap contributors" });
      outline.remove(); names.remove();
      tiles.addTo(map);
      box!.classList.add("street");
    } else {
      tiles?.remove();
      outline.addTo(map); names.addTo(map);
      box!.classList.remove("street");
      drawNames();
    }
  });

  /** Town and country names for the offline map, more as you zoom in, never overlapping. */
  function drawNames() {
    if (!map || !names || useTiles) return;
    names.clearLayers();
    const z = map.getZoom();
    const b = map.getBounds().pad(0.05);
    const taken = new Set<string>();
    const free = (lat: number, lon: number, w: number) => {
      const p = map!.latLngToContainerPoint([lat, lon]);
      const keys: string[] = [];
      for (let dx = -w; dx <= w; dx++) keys.push(`${Math.floor(p.x / 70) + dx},${Math.floor(p.y / 20)}`);
      if (keys.some((k) => taken.has(k))) return false;
      keys.forEach((k) => taken.add(k));
      return true;
    };
    const lbl = (lat: number, lon: number, html: string, cls: string) =>
      names!.addLayer(L.marker([lat, lon], { interactive: false, keyboard: false, icon: L.divIcon({ className: cls, html, iconSize: [0, 0] }) }));
    if (z <= 6) {
      let n = 0;
      for (const c of countryNames) {
        if (n > 60) break;
        if (!b.contains([c.lat, c.lon]) || c.area < 40 / 2 ** z) continue;
        if (!free(c.lat, c.lon, 1)) continue;
        lbl(c.lat, c.lon, `<span>${esc(c.name)}</span>`, "cname"); n++;
      }
    }
    if (!gz) return;
    const minPop = z <= 2 ? 8e6 : z <= 3 ? 3e6 : z <= 4 ? 1e6 : z <= 5 ? 3e5 : z <= 6 ? 1e5 : z <= 7 ? 3e4 : z <= 8 ? 1e4 : z <= 10 ? 1000 : 0;
    let n = 0;
    for (const t of gz.towns) {
      if (t.pop < minPop) break; // biggest first
      if (n >= 180) break;
      if (!b.contains([t.lat, t.lon])) continue;
      if (!free(t.lat, t.lon, 0)) continue;
      lbl(t.lat, t.lon, `<i></i><span>${esc(t.name)}</span>`, t.pop >= 1e6 ? "town big" : "town"); n++;
    }
  }
  const esc = (s: string) => s.replace(/[&<>"]/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;" })[c]!);

  // Redraw markers when the data, the filter or the selection changes.
  $effect(() => {
    const pts = placed, ph = photos, ready = photosRead && !!gz;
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
        L.polyline([[a.lat, a.lon], [b.lat, b.lon]], { color: hot ? "#d23030" : "#555", weight: hot ? 2.5 : 1.2, dashArray: "5 4", interactive: false }).addTo(marks!);
      }
      const labels = pts.length <= 60;
      for (const { e, p } of pts) {
        const on = sel.has(e.id);
        const rough = p.level === "country";
        const m = L.circleMarker([p.lat, p.lon], {
          radius: rough ? 11 : on ? 9 : 7,
          color: on ? "#000" : typeColor(e.type),
          weight: on ? 3 : 2.5,
          dashArray: p.approx ? "3 3" : undefined,
          fillColor: "#fff",
          fillOpacity: rough ? 0.5 : 1,
        });
        const where = p.approx ? `<br><span class="mwhere">≈ ${esc(p.approx)}${rough ? " (country only)" : ""}</span>` : "";
        m.bindTooltip(`<b>${esc(nameOf(e))}</b> · ${esc(e.type)}${where}`, { permanent: labels || on, direction: "right", offset: [9, 0], className: "mlabel" });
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
    if (ll.length === 1) map.setView(ll[0], 9);
    else map.fitBounds(L.latLngBounds(ll), { padding: [50, 50], maxZoom: 12 });
  }

  async function place(e: Entity, lat: number, lon: number, source: string) {
    placing = null;
    lat = Number(lat.toFixed(5));
    lon = Number(L.Util.wrapNum(lon, [-180, 180], true).toFixed(5));
    const attrs = { ...e.attrs };
    for (const k of Object.keys(attrs)) if (["lat", "latitude", "lon", "lng", "long", "longitude", "location source"].includes(k.toLowerCase())) delete attrs[k];
    await act(() => api.entityUpsert({ ...e, attrs: { ...attrs, lat: String(lat), lon: String(lon), "location source": source } }), `${nameOf(e)} placed at ${lat}, ${lon} (Ctrl+Z undoes)`);
  }
  function startPlacing() {
    if (!one) return;
    placing = one;
    toast(`Click the map where ${nameOf(one)} is (Esc cancels)`);
  }

  // ---------- search ----------
  $effect(() => {
    const t = q, g = gz;
    if (!g || t.trim().length < 2) { hits = []; return; }
    hits = suggest(g, t, 8).map((m) => ({ label: m.label, lat: m.lat, lon: m.lon, level: m.level, online: false }));
  });
  async function searchOnline() {
    if (!q.trim()) return;
    onlineBusy = true;
    try {
      const r = await api.placesOnline(q);
      const on = r.map((x) => ({ label: x.label, lat: x.lat, lon: x.lon, level: x.kind, online: true }));
      hits = [...on, ...hits.filter((h) => !h.online)];
      listOpen = true;
      if (!on.length) toast("OpenStreetMap found nothing for that", true);
    } catch (e) {
      toast(errText(e), true);
    } finally {
      onlineBusy = false;
    }
  }
  // Online answers name what they are: a city, a suburb, or a street, a building…
  const zoomFor = (h: Hit) =>
    h.level === "country" ? 5 : !h.online ? 12 : ["country", "state", "region", "province"].includes(h.level) ? 7
      : ["city", "municipality", "county"].includes(h.level) ? 11 : ["town", "village", "city_district", "district", "administrative"].includes(h.level) ? 13
      : ["suburb", "quarter", "neighbourhood", "hamlet"].includes(h.level) ? 15 : 17;
  function go(h: Hit) {
    chosen = h;
    listOpen = false;
    if (!map) return;
    pin?.remove();
    pin = L.marker([h.lat, h.lon], { icon: L.divIcon({ className: "mpin", html: "<b></b>", iconSize: [18, 26], iconAnchor: [9, 26] }), interactive: false }).addTo(map);
    map.flyTo([h.lat, h.lon], zoomFor(h), { duration: 0.6 });
  }
  function clearChosen() { chosen = null; pin?.remove(); pin = null; }
  const source = (h: Hit) => (h.online ? "OpenStreetMap Nominatim" : "GeoNames place list");
  async function addLocation(h: Hit) {
    const value = h.label.length > 120 ? h.label.slice(0, 117) + "…" : h.label;
    const made = await act(() => api.entityUpsert({ type: "Location", value, attrs: { lat: h.lat.toFixed(5), lon: h.lon.toFixed(5), "location source": source(h) } }), `Location node added: ${value}`);
    if (made) { app.selection = [{ kind: "entity", id: made.id }]; clearChosen(); }
  }
  function onSearchKey(ev: KeyboardEvent) {
    if (ev.key === "Enter") {
      ev.preventDefault();
      if (hits.length) go(hits[0]);
      else searchOnline();
    } else if (ev.key === "Escape") { listOpen = false; (ev.target as HTMLElement).blur(); }
  }
  function onKey(ev: KeyboardEvent) {
    if (ev.key === "Escape" && placing) { placing = null; ev.stopPropagation(); }
  }
</script>

<svelte:window onkeydown={onKey} />

<div class="mv">
  <div class="toolbar">
    <button onclick={() => (app.view = "graph")} title="Back to the graph (M)">Graph</button>
    <button onclick={fitAll} disabled={!placed.length && !photos.length} title="Show everything that has a place">Fit</button>
    <div class="search">
      <input placeholder={gz ? "Find a town or an address…" : "Loading place names…"} bind:value={q} disabled={!gz}
        onfocus={() => (listOpen = true)} oninput={() => (listOpen = true)} onkeydown={onSearchKey} />
      {#if q}<button class="ghost clear" title="Clear" onclick={() => { q = ""; hits = []; listOpen = false; }}>×</button>{/if}
      {#if listOpen && q.trim().length >= 2}
        <div class="list">
          {#each hits as h, i (i)}
            <button class="hit" onclick={() => go(h)}>
              <span class="ell">{h.label}</span>
              <span class="muted tag">{h.online ? `online · ${h.level}` : h.level === "country" ? "country" : "offline"}</span>
            </button>
          {:else}
            <div class="muted none">No town by that name in the offline list.</div>
          {/each}
          <button class="hit online" onclick={searchOnline} disabled={onlineBusy}>
            {onlineBusy ? "Searching…" : `Search online for “${q.trim()}”`}
            <span class="muted tag">sends the text to openstreetmap.org</span>
          </button>
        </div>
      {/if}
    </div>
    {#if one}
      <button class:primary={!!placing} onclick={() => (placing ? (placing = null) : startPlacing())} title="Set this node's lat and lon fields by clicking the map">
        {placing ? "Click the map…" : `Place ${nameOf(one)}`}
      </button>
    {/if}
    <span class="grow"></span>
    <label title="Street map from openstreetmap.org: it then sees the area you look at. Off: nothing leaves this computer.">
      <input type="checkbox" bind:checked={useTiles} /> Street map
    </label>
    <label title="Put nodes that only have a country (whois country: US) in the middle of that country">
      <input type="checkbox" bind:checked={countryGuess} /> Country guesses
    </label>
    <span class="muted count">{placed.length}/{shown.entities.length} nodes · {photos.length} photo{photos.length === 1 ? "" : "s"}</span>
  </div>
  {#if chosen}
    <div class="chosen">
      <span class="ell grow"><b>{chosen.label}</b> <span class="muted mono">{chosen.lat.toFixed(4)}, {chosen.lon.toFixed(4)} · {chosen.online ? "OpenStreetMap" : "offline list"}</span></span>
      {#if one}<button class="primary" onclick={() => { const c = chosen!; place(one!, c.lat, c.lon, source(c)); clearChosen(); }}>Put {nameOf(one)} here</button>{/if}
      <button onclick={() => addLocation(chosen!)}>Add as Location node</button>
      <button class="ghost" onclick={clearChosen} title="Close">×</button>
    </div>
  {/if}
  <div class="map" class:placing={!!placing} bind:this={box}></div>
  {#if gz && !placed.length && !photos.length}
    <div class="empty">
      <strong>Nothing on the map yet.</strong>
      <p>Nodes show up when they have a place: a Location node like <em>Malatya</em> or <em>Kadıköy, İstanbul</em>,
        an <em>address</em> or <em>city</em> field, <em>lat</em>/<em>lon</em> fields, or a photo with GPS data.
        Or select a node and press <em>Place</em>, or find an address above.</p>
    </div>
  {/if}
</div>

<style>
  .mv { position: absolute; inset: 0; display: flex; flex-direction: column; background: #fff; z-index: 20; }
  .toolbar { display: flex; flex-wrap: wrap; align-items: center; gap: 6px; padding: 6px 8px; border-bottom: 1px solid var(--line); position: relative; z-index: 1000; background: #fff; }
  .toolbar label { display: flex; gap: 4px; align-items: center; white-space: nowrap; }
  .toolbar label input { width: auto; }
  .count { white-space: nowrap; font-size: 12px; }
  .search { position: relative; flex: 1 1 220px; max-width: 360px; }
  .search input { width: 100%; padding-right: 24px; }
  .clear { position: absolute; right: 2px; top: 50%; transform: translateY(-50%); padding: 0 6px; color: var(--muted); }
  .list { position: absolute; top: 100%; left: 0; min-width: min(560px, 80vw); margin-top: 2px; background: #fff; border: 1px solid var(--line-strong); border-radius: 5px; box-shadow: 0 6px 18px rgba(0,0,0,.14); max-height: 340px; overflow: auto; }
  .hit .ell { min-width: 0; }
  .hit { display: flex; justify-content: space-between; gap: 8px; width: 100%; border: 0; border-bottom: 1px solid var(--line); border-radius: 0; background: none; text-align: left; padding: 6px 8px; }
  .hit:hover { background: #f3f6fa; }
  .hit.online { flex-direction: column; color: #1e5fd2; }
  .tag { font-size: 11px; white-space: nowrap; }
  .none { padding: 6px 8px; font-size: 12px; }
  .ell { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .chosen { display: flex; align-items: center; gap: 6px; padding: 5px 8px; background: #eef4ff; border-bottom: 1px solid var(--line); }
  .map { flex: 1; min-height: 0; background: #cddff0; }
  .map:global(.street) { background: #e8e4dc; }
  .map.placing, .map.placing :global(.leaflet-grab) { cursor: crosshair; }
  .empty { position: absolute; top: 90px; left: 50%; transform: translateX(-50%); z-index: 500; background: #fff; border: 1px solid var(--line-strong); border-radius: 6px; padding: 10px 14px; max-width: 440px; }
  .empty p { margin: 4px 0 0; }
  :global(.mlabel) { padding: 1px 5px; font-size: 11px; box-shadow: 0 1px 3px rgba(0,0,0,.15); border-color: #bbb; }
  :global(.mwhere) { color: #666; font-size: 10px; }
  :global(.mphoto img) { width: 44px; height: 34px; object-fit: cover; border: 2px solid #fff; outline: 1px solid #888; border-radius: 3px; display: block; }
  :global(.mphoto.on img) { outline: 3px solid #000; }
  :global(.cname span) { position: absolute; transform: translate(-50%, -50%); white-space: nowrap; font-size: 11px; letter-spacing: .12em; text-transform: uppercase; color: #8c8270; font-weight: 600; text-shadow: 0 0 3px #f5f2ea, 0 0 3px #f5f2ea; }
  :global(.town i) { position: absolute; width: 5px; height: 5px; margin: -2.5px 0 0 -2.5px; border-radius: 50%; background: #3a3a3a; border: 1px solid #fff; }
  :global(.town span) { position: absolute; left: 5px; top: -8px; white-space: nowrap; font-size: 11px; color: #333; text-shadow: 0 0 3px #fff, 0 0 3px #fff, 0 0 3px #fff; }
  :global(.town.big span) { font-size: 12px; font-weight: 600; color: #222; }
  :global(.town.big i) { width: 7px; height: 7px; margin: -3.5px 0 0 -3.5px; }
  :global(.mpin b) { position: absolute; left: 0; top: 0; width: 18px; height: 18px; border-radius: 50% 50% 50% 0; background: #d23030; transform: rotate(-45deg); border: 2px solid #fff; box-shadow: 0 1px 4px rgba(0,0,0,.4); }
</style>
