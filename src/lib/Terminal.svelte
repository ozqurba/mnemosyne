<script lang="ts">
  import { onMount } from "svelte";
  import { Terminal } from "@xterm/xterm";
  import { FitAddon } from "@xterm/addon-fit";
  import "@xterm/xterm/css/xterm.css";
  import { listen } from "@tauri-apps/api/event";
  import { api, errText } from "./api";
  import { toast } from "./state.svelte";

  let { active, onexit, register }: {
    active: boolean;
    onexit: () => void;
    /** Gives the dock a way to read this terminal's selection (or recent output). */
    register: (get: () => { text: string; selected: boolean }) => void;
  } = $props();

  let box: HTMLDivElement;
  let term: Terminal;
  let fit: FitAddon;
  let ptyId: number | null = null;

  function resize() {
    if (!term || !box || box.clientWidth < 20) return;
    try { fit.fit(); } catch { return; }
    if (ptyId !== null) api.ptyResize(ptyId, term.cols, term.rows).catch(() => {});
  }

  $effect(() => {
    if (active && term) queueMicrotask(() => { resize(); term.focus(); });
  });

  function recent(lines = 300) {
    const b = term.buffer.active;
    const out: string[] = [];
    for (let i = Math.max(0, b.length - lines); i < b.length; i++) out.push(b.getLine(i)?.translateToString(true) ?? "");
    return out.join("\n").trim();
  }

  onMount(() => {
    term = new Terminal({
      fontFamily: "ui-monospace, 'JetBrains Mono', 'DejaVu Sans Mono', monospace",
      fontSize: 13,
      scrollback: 10000,
      cursorBlink: true,
      theme: {
        background: "#ffffff", foreground: "#1f2328", cursor: "#1f2328", cursorAccent: "#ffffff",
        selectionBackground: "#b6d4fe",
        black: "#24292f", red: "#cf222e", green: "#116329", yellow: "#4d2d00", blue: "#0969da",
        magenta: "#8250df", cyan: "#1b7c83", white: "#6e7781",
        brightBlack: "#57606a", brightRed: "#a40e26", brightGreen: "#1a7f37", brightYellow: "#633c01",
        brightBlue: "#218bff", brightMagenta: "#a475f9", brightCyan: "#3192aa", brightWhite: "#8c959f",
      },
    });
    fit = new FitAddon();
    term.loadAddon(fit);
    term.open(box);
    register(() => {
      const s = term.getSelection();
      return s.trim() ? { text: s, selected: true } : { text: recent(), selected: false };
    });

    // Ctrl+Shift+C / Ctrl+Shift+V, like other Linux terminals. Done in Rust: the
    // webview clipboard is not reliable in WebKitGTK.
    term.attachCustomKeyEventHandler((e) => {
      // Ctrl+J shows or hides the dock; do not also send a line feed to the shell.
      if (e.ctrlKey && !e.shiftKey && !e.altKey && e.key.toLowerCase() === "j") return false;
      if (e.type !== "keydown" || !e.ctrlKey || !e.shiftKey) return true;
      const k = e.key.toLowerCase();
      if (k === "c") {
        const s = term.getSelection();
        if (s) api.clipboardSetText(s).then(() => toast("Copied")).catch((x) => toast(errText(x), true));
        return false;
      }
      if (k === "v") {
        api.clipboardText().then((t) => term.paste(t)).catch((x) => toast(errText(x), true));
        return false;
      }
      return true;
    });

    let alive = true;
    const unsub: (() => void)[] = [];
    const decode = (b64: string) => Uint8Array.from(atob(b64), (c) => c.charCodeAt(0));
    (async () => {
      unsub.push(await listen<{ id: number; data: string }>("pty-data", (ev) => {
        if (ev.payload.id === ptyId) term.write(decode(ev.payload.data));
      }));
      unsub.push(await listen<number>("pty-exit", (ev) => {
        if (ev.payload === ptyId) { ptyId = null; if (alive) onexit(); }
      }));
      try { fit.fit(); } catch { /* not visible yet */ }
      try {
        ptyId = await api.ptyOpen(term.cols, term.rows);
        if (!alive) api.ptyClose(ptyId);
      } catch (e) {
        term.write(`\r\nCould not start a shell: ${errText(e)}\r\n`);
      }
    })();
    term.onData((d) => { if (ptyId !== null) api.ptyWrite(ptyId, d).catch(() => {}); });
    const ro = new ResizeObserver(() => resize());
    ro.observe(box);
    if (active) term.focus();
    return () => {
      alive = false;
      ro.disconnect();
      unsub.forEach((u) => u());
      if (ptyId !== null) api.ptyClose(ptyId);
      term.dispose();
    };
  });
</script>

<div class="term" class:hidden={!active} bind:this={box}></div>

<style>
  .term { position: absolute; inset: 4px 0 0 8px; }
  .hidden { visibility: hidden; pointer-events: none; }
</style>
