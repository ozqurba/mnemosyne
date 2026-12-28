<script lang="ts">
  import { onMount } from "svelte";
  import { api, fileUrl, type Card } from "./api";
  import { app, act, ask, nameOf } from "./state.svelte";

  type Filter = "all" | "photo" | "note" | "unlinked";
  let filter = $state<Filter>("all");
  let composing = $state(false);
  let draft = $state("");
  let draftBox = $state<HTMLTextAreaElement>();
  let editing = $state<number | null>(null);
  let editText = $state("");
  let editUrl = $state("");
  let editBox = $state<HTMLTextAreaElement>();
  let fileDrop = $state(false);

  const cards = $derived(
    app.graph.cards.filter((c) =>
      filter === "all" ? true : filter === "unlinked" ? !c.entities.length : c.kind === filter
    )
  );
  const isSelected = (c: Card) => app.selection.some((s) => s.kind === "card" && s.id === c.id);

  function newNote() {
    composing = true;
    setTimeout(() => draftBox?.focus(), 0);
  }
  async function saveDraft() {
    if (!draft.trim()) return;
    const c = await act(() => api.noteAdd(draft.trim()), "Note added");
    if (c) {
      draft = "";
      composing = false;
      // A note written while one node is selected is linked to it right away.
      const one = app.selection.length === 1 && app.selection[0].kind === "entity" ? app.selection[0].id : null;
      if (one !== null) await act(() => api.cardLink(c.id, one, true), `Linked to ${nameOf(one)}`);
    }
  }

  function startEdit(c: Card) {
    editing = c.id;
    editText = c.text;
    editUrl = c.source_url;
    setTimeout(() => editBox?.focus(), 0);
  }
  async function saveEdit(c: Card) {
    await act(() => api.cardUpdate(c.id, editText, editUrl), "Saved");
    editing = null;
  }
  async function remove(c: Card) {
    const msg = c.kind === "photo"
      ? "Remove this photo from the board? The original file stays in shots/ and in MANIFEST.csv."
      : "Delete this note?";
    if (await ask(msg, "Remove")) await act(() => api.cardDelete(c.id), "Removed");
  }

  /** Drag a card with plain pointer events (GTK drag and drop is unreliable on Wayland).
   *  On release the graph gets a "mnemo-card-drop" event and links the card to the node under it. */
  function pointerDown(ev: PointerEvent, c: Card) {
    if (ev.button !== 0 || (ev.target as HTMLElement).closest("button.small, .chip, textarea, input")) return;
    const x0 = ev.clientX, y0 = ev.clientY;
    let dragging = false;
    const label = c.kind === "photo" ? `Photo ${c.sha256.slice(0, 8)}` : c.text.slice(0, 40);
    const move = (e: PointerEvent) => {
      if (!dragging && Math.hypot(e.clientX - x0, e.clientY - y0) < 6) return;
      dragging = true;
      e.preventDefault();
      app.dragCard = { id: c.id, x: e.clientX, y: e.clientY, label };
    };
    const up = (e: PointerEvent) => {
      window.removeEventListener("pointermove", move);
      window.removeEventListener("pointerup", up);
      if (!dragging) return;
      app.dragCard = null;
      suppressClick = true;
      setTimeout(() => (suppressClick = false), 0);
      window.dispatchEvent(new CustomEvent("mnemo-card-drop", { detail: { id: c.id, x: e.clientX, y: e.clientY } }));
    };
    window.addEventListener("pointermove", move);
    window.addEventListener("pointerup", up);
  }
  let suppressClick = false;

  // Image files dragged in from the file manager.
  function onDragOver(ev: DragEvent) {
    if (ev.dataTransfer?.types.includes("Files")) {
      ev.preventDefault();
      fileDrop = true;
    }
  }
  async function onDrop(ev: DragEvent) {
    fileDrop = false;
    const files = [...(ev.dataTransfer?.files ?? [])].filter((f) => f.type.startsWith("image/"));
    if (!files.length) return;
    ev.preventDefault();
    for (const f of files) {
      const ext = f.name.includes(".") ? f.name.split(".").pop()! : f.type.split("/")[1];
      await act(async () => api.photoAdd(new Uint8Array(await f.arrayBuffer()), ext, `drop ${f.name}`), "Photo added");
    }
  }

  function onKey(ev: KeyboardEvent) {
    if (app.ask) return;
    const t = ev.target as HTMLElement;
    if (["INPUT", "TEXTAREA", "SELECT"].includes(t?.tagName) || ev.ctrlKey || ev.metaKey || ev.altKey) return;
    if (ev.key === "n") { ev.preventDefault(); newNote(); }
  }
  onMount(() => {
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  });
</script>

<div class="rp" class:drop={fileDrop} role="region" aria-label="Photos and notes" ondragover={onDragOver} ondragleave={() => (fileDrop = false)} ondrop={onDrop}>
  <div class="head">
    <div class="row">
      {#each [["all", "All"], ["photo", "Photos"], ["note", "Notes"], ["unlinked", "Not linked"]] as [k, label]}
        <button class:on={filter === k} onclick={() => (filter = k as Filter)}>{label}</button>
      {/each}
    </div>
    <button class="primary" onclick={newNote} title="New note (N)">New note</button>
  </div>

  {#if composing}
    <div class="compose">
      <textarea
        bind:this={draftBox}
        bind:value={draft}
        rows="5"
        placeholder="What you saw, where, and why it matters"
        onkeydown={(e) => {
          if (e.key === "Enter" && (e.ctrlKey || e.metaKey)) { e.preventDefault(); saveDraft(); }
          if (e.key === "Escape") composing = false;
        }}
      ></textarea>
      <div class="row" style="justify-content:flex-end; margin-top:4px">
        <span class="muted grow"><kbd>Ctrl</kbd>+<kbd>Enter</kbd> to save</span>
        <button class="ghost" onclick={() => (composing = false)}>Cancel</button>
        <button class="primary" onclick={saveDraft}>Save note</button>
      </div>
    </div>
  {/if}

  {#if !app.graph.cards.length && !composing}
    <div class="empty muted">
      Paste a screenshot with <kbd>Ctrl</kbd>+<kbd>V</kbd>, drop image files here, or write a note.
    </div>
  {/if}

  {#each cards as c (c.id)}
    <div
      class="card"
      class:sel={isSelected(c)}
      class:unlinked={!c.entities.length}
      onpointerdown={(e) => pointerDown(e, c)}
      onclickcapture={(e) => { if (suppressClick) { e.stopPropagation(); e.preventDefault(); } }}
      role="listitem"
    >
      {#if c.kind === "photo"}
        <button class="ghost img" onclick={() => (app.viewerCard = c.id)} title="Open large">
          <img src={fileUrl(c.path)} alt="" draggable="false" />
        </button>
      {/if}

      {#if editing === c.id}
        <textarea bind:this={editBox} bind:value={editText} rows="4"
          onkeydown={(e) => {
            if (e.key === "Enter" && (e.ctrlKey || e.metaKey)) { e.preventDefault(); saveEdit(c); }
            if (e.key === "Escape") editing = null;
          }} placeholder={c.kind === "photo" ? "Caption" : ""}></textarea>
        {#if c.kind === "photo"}
          <input bind:value={editUrl} placeholder="https://source-page.example" style="margin-top:4px" />
        {/if}
        <div class="row" style="justify-content:flex-end; margin-top:4px">
          <button class="ghost" onclick={() => (editing = null)}>Cancel</button>
          <button class="primary" onclick={() => saveEdit(c)}>Save</button>
        </div>
      {:else}
        {#if c.text}
          <button class="ghost body" class:note={c.kind === "note"} onclick={() => (app.selection = [{ kind: "card", id: c.id }])}>{c.text}</button>
        {/if}
        {#if c.source_url}<div class="muted url" title={c.source_url}>{c.source_url}</div>{/if}
        <div class="meta">
          <span class="muted mono stamp" title="{c.captured_utc}{c.sha256 ? ` · sha256 ${c.sha256}` : ""}">{c.captured_utc.slice(0, 16).replace("T", " ")}</span>
          <span class="grow"></span>
          <button class="ghost small" onclick={() => startEdit(c)}>Edit</button>
          <button class="ghost small" onclick={() => (app.selection = [{ kind: "card", id: c.id }])}>Details</button>
          <button class="ghost small danger" onclick={() => remove(c)}>Remove</button>
        </div>
        <div class="links">
          {#each c.entities as id}
            <button class="chip" onclick={() => (app.selection = [{ kind: "entity", id }])}>{nameOf(id)}</button>
          {:else}
            <span class="muted small">Not linked · drag onto a node</span>
          {/each}
        </div>
      {/if}
    </div>
  {/each}
</div>

<style>
  .rp { padding: 8px 10px 24px; min-height: 100%; }
  .rp.drop { outline: 2px dashed var(--accent); outline-offset: -4px; }
  .head { display: flex; justify-content: space-between; gap: 6px; flex-wrap: wrap; margin-bottom: 8px; }
  .head .row button { padding: 2px 7px; font-size: 12px; }
  .compose { background: #fff; border: 1px solid var(--line-strong); border-radius: 6px; padding: 6px; margin-bottom: 8px; }
  .empty { padding: 30px 10px; text-align: center; line-height: 2; }
  .card {
    background: #fff; border: 1px solid var(--line); border-radius: 6px; padding: 6px; margin-bottom: 8px;
    cursor: grab; user-select: none;
  }
  .card.unlinked { border-left: 3px solid #e0a800; }
  .card.sel { border-color: #111; box-shadow: 0 0 0 1px #111; }
  .img { padding: 0; width: 100%; display: block; }
  .img img { width: 100%; max-height: 220px; object-fit: contain; background: #f3f3f3; display: block; }
  .body {
    display: block; width: 100%; text-align: left; white-space: pre-wrap; padding: 4px; margin-top: 4px;
    max-height: 160px; overflow: hidden;
  }
  .body.note { background: var(--note); }
  .url { font-size: 11px; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; margin-top: 2px; }
  .meta { display: flex; align-items: center; gap: 2px; margin-top: 4px; flex-wrap: wrap; }
  .stamp { white-space: nowrap; font-size: 11px; }
  .small { font-size: 11px; padding: 1px 5px; }
  .links { display: flex; flex-wrap: wrap; gap: 4px; margin-top: 4px; }
  .chip { cursor: pointer; }
</style>
