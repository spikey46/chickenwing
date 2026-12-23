<!-- ChickenWing - one terminal tab (xterm.js on a backend PTY).
     SPDX-License-Identifier: GPL-3.0-or-later -->
<script lang="ts">
  import { theme, termThemes } from "./theme.svelte";
  import { onMount } from "svelte";
  import { Terminal } from "@xterm/xterm";
  import { FitAddon } from "@xterm/addon-fit";
  import { WebLinksAddon } from "@xterm/addon-web-links";
  import { listen } from "@tauri-apps/api/event";
  import { api, type Group, type Host, type Login } from "./api";
  import { writers } from "./writers";
  import "@xterm/xterm/css/xterm.css";

  let {
    host = null,
    active = false,
    onexit = (_code: number | null) => {},
    onclose = () => {},
    groups = [],
    logins = [],
    paneId = "",
    broadcastTo = () => null,
  }: { paneId?: string; broadcastTo?: () => string[] | null; groups?: Group[]; logins?: Login[]; host?: Host | null; active?: boolean; onexit?: (code: number | null) => void; onclose?: () => void } = $props();

  let el: HTMLDivElement;
  let term: Terminal;
  let fit: FitAddon;
  let sid: string | null = null;
  $effect(() => { const t = termThemes[theme.mode]; if (term) term.options.theme = t; });
  let done = false; // session over, waiting for Enter to close the tab

  function refit() {
    if (!term || !el || el.offsetParent === null) return;
    try {
      fit.fit();
      if (sid) api.resize(sid, term.cols, term.rows);
    } catch {}
  }

  $effect(() => {
    if (active) requestAnimationFrame(() => { refit(); term?.focus(); });
  });

  onMount(() => {
    term = new Terminal({
      cursorBlink: true,
      fontFamily: "'JetBrains Mono', 'Fira Code', 'DejaVu Sans Mono', monospace",
      fontSize: 13.5,
      scrollback: 20000,
      allowProposedApi: true,
      theme: termThemes[theme.mode],
    });
    fit = new FitAddon();
    term.loadAddon(fit);
    term.loadAddon(new WebLinksAddon());
    term.open(el);
    fit.fit();

    const unlisteners: Array<() => void> = [];
    const pending: { id: string; data: Uint8Array }[] = [];
    let ready = false;

    const l1 = listen<{ id: string; data: number[] }>("pty-data", (e) => {
      if (e.payload.id !== sid) {
        if (!ready) pending.push({ id: e.payload.id, data: new Uint8Array(e.payload.data) }); // may be ours, id not known yet
        return;
      }
      term.write(new Uint8Array(e.payload.data));
    });
    l1.then((u) => unlisteners.push(u));

    const exits = new Map<string, number | null>(); // exits seen before our id was known
    const ended = (code: number | null) => {
      term.write(`\r\n\x1b[38;2;242;153;74m── flew the coop${code != null ? ` (exit ${code})` : ""} · press Enter to close ──\x1b[0m\r\n`);
      sid = null;
      done = true;
      onexit(code);
    };
    const l2 = listen<{ id: string; code: number | null }>("pty-exit", (e) => {
      if (e.payload.id === sid) ended(e.payload.code);
      else if (!ready) exits.set(e.payload.id, e.payload.code);
    });
    l2.then((u) => unlisteners.push(u));

    // start the process only after both listeners are registered, so no output is lost
    Promise.all([l1, l2])
      .then(() => (host ? api.openSsh(host, groups, logins, term.cols, term.rows) : api.openLocal(term.cols, term.rows)))
      .then((id) => {
        sid = id;
        ready = true;
        for (const p of pending) if (p.id === id) term.write(p.data);
        pending.length = 0;
        if (exits.has(id)) ended(exits.get(id) ?? null);
      })
      .catch((err) => term.write(`\x1b[31m${err}\x1b[0m\r\n`));

    if (paneId) writers.set(paneId, (d) => { if (sid) api.write(sid, d); });
    term.onData((d) => {
      const all = sid ? broadcastTo() : null;
      if (all && all.length > 1) for (const id of all) writers.get(id)?.(d);
      else if (sid) api.write(sid, d);
      else if (done && d.includes("\r")) onclose();
    });

    const ro = new ResizeObserver(() => refit());
    ro.observe(el);

    return () => {
      ro.disconnect();
      if (paneId) writers.delete(paneId);
      unlisteners.forEach((u) => u());
      if (sid) api.kill(sid);
      term.dispose();
    };
  });
</script>

<div class="term" bind:this={el}></div>

<style>
  .term {
    width: 100%;
    height: 100%;
    padding: 8px 4px 4px 10px;
    box-sizing: border-box;
    background: var(--term-bg);
  }
</style>
