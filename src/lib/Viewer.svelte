<script lang="ts">
  import { fileUrl } from "./api";
  import { app, cardById, nameOf } from "./state.svelte";
  const card = $derived(app.viewerCard !== null ? cardById(app.viewerCard) : undefined);
  const close = () => (app.viewerCard = null);
</script>

<svelte:window onkeydown={(e) => e.key === "Escape" && close()} />

{#if card}
  <div class="back" role="presentation" onclick={close}>
    <div class="box" role="dialog" aria-label="Photo" tabindex="-1" onclick={(e) => e.stopPropagation()} onkeydown={() => {}}>
      <img src={fileUrl(card.path)} alt="" />
      <div class="info">
        <div class="mono">sha256 {card.sha256}</div>
        <div class="muted">Captured {card.captured_utc}{card.source_url ? ` · ${card.source_url}` : ""}</div>
        {#if card.text}<div>{card.text}</div>{/if}
        <div class="muted">Linked to: {card.entities.map(nameOf).join(", ") || "nothing yet"}</div>
        <div class="muted mono">{card.path}</div>
      </div>
      <button class="close" onclick={close}>Close</button>
    </div>
  </div>
{/if}

<style>
  .back {
    position: fixed; inset: 0; z-index: 100; background: rgba(0, 0, 0, 0.6);
    display: grid; place-items: center; overflow: auto; padding: 24px;
  }
  .box {
    background: #fff; padding: 12px; border-radius: 6px; max-width: 92vw; position: relative;
    display: flex; flex-direction: column; align-items: center;
  }
  img { width: auto; height: auto; max-width: 88vw; max-height: 72vh; object-fit: contain; display: block; }
  .info { margin-top: 8px; line-height: 1.6; word-break: break-all; align-self: stretch; max-width: 88vw; }
  .close { position: absolute; top: 8px; right: 8px; }
</style>
