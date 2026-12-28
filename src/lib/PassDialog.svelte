<script lang="ts">
  // Asks a passphrase for a locked case (twice when a new one is set). Nothing is kept here.
  import { app } from "./state.svelte";

  const p = app.pass!;
  let one = $state("");
  let two = $state("");
  let show = $state(false);
  let input = $state<HTMLInputElement>();
  $effect(() => input?.focus());

  const short = $derived(p.confirm && one.length > 0 && one.length < 10);
  const differ = $derived(p.confirm && two.length > 0 && one !== two);
  const ok = $derived(one.length > 0 && (!p.confirm || (one.length >= 10 && one === two)));

  function done(v: string | null) {
    one = two = "";
    p.resolve(v);
  }
  function onKey(ev: KeyboardEvent) {
    if (ev.key === "Escape") { ev.preventDefault(); done(null); }
  }
</script>

<svelte:window onkeydown={onKey} />

<div class="back" role="presentation">
  <form class="box" aria-label={p.title} onsubmit={(e) => { e.preventDefault(); if (ok) done(one); }}>
    <h2>{p.title}</h2>
    {#if p.message}<p class="msg">{p.message}</p>{/if}
    {#if p.error}<p class="err">{p.error}</p>{/if}
    <label for="pp1">Passphrase</label>
    <input id="pp1" bind:this={input} type={show ? "text" : "password"} bind:value={one} autocomplete="off" spellcheck="false" />
    {#if p.confirm}
      <label for="pp2">Again</label>
      <input id="pp2" type={show ? "text" : "password"} bind:value={two} autocomplete="off" spellcheck="false" />
      <p class="small" class:err={short || differ}>{short ? "At least 10 characters: a short sentence is good." : differ ? "The two are not the same." : "A short sentence you can remember is stronger than a clever word."}</p>
    {/if}
    <label class="check"><input type="checkbox" bind:checked={show} /> Show</label>
    <div class="row foot">
      <span class="grow"></span>
      <button type="button" onclick={() => done(null)}>Cancel</button>
      <button class="primary" type="submit" disabled={!ok}>{p.ok}</button>
    </div>
  </form>
</div>

<style>
  .back { position: fixed; inset: 0; z-index: 160; background: rgba(0, 0, 0, 0.35); display: grid; place-items: center; }
  .box { background: #fff; border: 1px solid var(--line-strong); border-radius: 6px; width: min(440px, 94vw); padding: 14px 16px; }
  h2 { font-size: 15px; margin: 0 0 8px; }
  .msg { white-space: pre-line; margin: 0 0 6px; }
  .err { color: var(--danger); }
  .small { font-size: 12px; margin: 4px 0; color: var(--muted); }
  .small.err { color: var(--danger); }
  input:not([type="checkbox"]) { width: 100%; box-sizing: border-box; }
  .check { display: flex; gap: 6px; align-items: center; margin-top: 6px; }
  .check input { width: auto; margin: 0; }
  .foot { gap: 8px; margin-top: 10px; }
</style>
