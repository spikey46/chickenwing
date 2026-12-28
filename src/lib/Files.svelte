<!-- ChickenWing - the files of a host over SFTP, as a pane beside (or instead of) a terminal.
     SPDX-License-Identifier: GPL-3.0-or-later -->
<script lang="ts">
  import { onMount } from "svelte";
  import { SvelteSet } from "svelte/reactivity";
  import { isTauri } from "@tauri-apps/api/core";
  import { listen } from "@tauri-apps/api/event";
  import { getCurrentWebview } from "@tauri-apps/api/webview";
  import { open as openDialog } from "@tauri-apps/plugin-dialog";
  import { api, type FileEntry, type Group, type Host, type Login } from "./api";
  import Icon from "./Icon.svelte";
  import { focusNow } from "./focus";

  let { host, groups, logins, visible = false, active = false }: { host: Host; groups: Group[]; logins: Login[]; visible?: boolean; active?: boolean } = $props();

  type Transfer = { id: string; title: string; name: string; done: number; total: number; state: "running" | "done" | "failed"; note: string };

  let el: HTMLDivElement;
  let sid = $state<string | null>(null);
  let gone = false; // closed while still connecting
  let home = "/";
  let path = $state("");
  let typed = $state("");
  let entries = $state<FileEntry[]>([]);
  let busy = $state(true);
  let error = $state("");
  let hiddenToo = $state(localStorage.getItem("files-hidden") === "1");
  $effect(() => localStorage.setItem("files-hidden", hiddenToo ? "1" : "0"));
  let sortBy = $state<"name" | "size" | "mtime">("name");
  let down = $state(false); // descending
  const sel = new SvelteSet<string>();
  let anchor = "";
  let transfers = $state<Transfer[]>([]);
  let over = $state(false); // files from outside are held over the pane
  let menu = $state<{ x: number; y: number } | null>(null);
  let ask = $state<{ kind: "mkdir" | "rename" | "delete" | "replace"; text: string; run: (text: string) => void } | null>(null);

  const join = (dir: string, name: string) => (dir.endsWith("/") ? dir + name : `${dir}/${name}`);
  const parent = (p: string) => p.replace(/\/[^/]*\/?$/, "") || "/";
  const rows = $derived(
    entries.filter((e) => hiddenToo || !e.name.startsWith(".")).sort((a, b) => {
      if (a.dir !== b.dir) return a.dir ? -1 : 1;
      const d = sortBy === "name" ? 0 : a[sortBy] - b[sortBy];
      return (d || a.name.localeCompare(b.name, undefined, { numeric: true })) * (down ? -1 : 1);
    }),
  );
  const picked = $derived(rows.filter((e) => sel.has(e.name)));
  const size = (n: number) => (n < 1024 ? `${n} B` : n < 1048576 ? `${(n / 1024).toFixed(0)} kB` : n < 1073741824 ? `${(n / 1048576).toFixed(1)} MB` : `${(n / 1073741824).toFixed(2)} GB`);
  const mode = (m: number) => [6, 3, 0].map((s) => ["r", "w", "x"].map((c, i) => ((m >> s) & (4 >> i) ? c : "-")).join("")).join("");

  async function connect() {
    busy = true; error = "";
    try {
      const [id, h] = await api.sftpOpen(host, groups, logins);
      if (gone) { api.sftpClose(id); return; }
      sid = id; home = h;
      await go(path || h);
    } catch (e) { error = `${e}`; busy = false; }
  }
  async function go(to: string) {
    if (!sid) return;
    busy = true; error = "";
    try {
      const [p, list] = await api.sftpList(sid, to);
      if (p !== path) { sel.clear(); anchor = ""; }
      path = typed = p; entries = list;
      for (const n of [...sel]) if (!list.some((e) => e.name === n)) sel.delete(n);
    } catch (e) { fail(e); }
    busy = false;
  }
  function fail(e: unknown) {
    error = `${e}`;
    if (error.includes("connection is closed")) { if (sid) api.sftpClose(sid); sid = null; }
  }
  const refresh = () => go(path);
  async function change(what: Promise<unknown>) {
    busy = true; error = "";
    try { await what; await refresh(); } catch (e) { const m = `${e}`; await refresh(); if (sid) error = m; else fail(m); busy = false; }
  }

  function click(e: MouseEvent, f: FileEntry) {
    if (e.ctrlKey || e.metaKey) { if (sel.has(f.name)) sel.delete(f.name); else sel.add(f.name); }
    else if (e.shiftKey && anchor) {
      const a = rows.findIndex((x) => x.name === anchor), b = rows.indexOf(f);
      sel.clear();
      for (const x of rows.slice(Math.min(a < 0 ? b : a, b), Math.max(a, b) + 1)) sel.add(x.name);
      return;
    } else { sel.clear(); sel.add(f.name); }
    anchor = f.name;
  }
  const enter = (f: FileEntry) => { if (f.dir) go(join(path, f.name)); else { sel.clear(); sel.add(f.name); download(); } };
  function sort(by: typeof sortBy) { if (sortBy === by) down = !down; else { sortBy = by; down = by !== "name"; } }

  async function transfer(upload: boolean, paths: string[], to: string) {
    if (!sid || !paths.length) return;
    const last = (p: string) => p.replace(/[\\/]+$/, "").split(/[\\/]/).pop() ?? p;
    const title = paths.length === 1 ? last(paths[0]) : `${paths.length} items`;
    transfers.push({ id: crypto.randomUUID(), title: `${upload ? "↑" : "↓"} ${title}`, name: "", done: 0, total: 0, state: "running", note: "" });
    const t = transfers[transfers.length - 1];
    try {
      const [n, skipped] = await api.sftpTransfer(sid, t.id, upload, paths, to);
      t.state = "done";
      t.note = `${n} file${n === 1 ? "" : "s"}${upload ? "" : ` in ${to}`}${skipped.length ? `, ${skipped.length} left out (links or names not possible here): ${skipped.slice(0, 3).join(", ")}${skipped.length > 3 ? "…" : ""}` : ""}`;
      if (!skipped.length) setTimeout(() => dismiss(t.id), 8000);
    } catch (e) { t.state = "failed"; t.note = `${e}`; }
    if (upload && sid && to === path) refresh();
  }
  const dismiss = (id: string) => (transfers = transfers.filter((t) => t.id !== id));
  async function download() {
    menu = null;
    const paths = picked.map((e) => join(path, e.name));
    if (!paths.length) return;
    const dir = await openDialog({ directory: true, title: "Download to" });
    if (typeof dir === "string") transfer(false, paths, dir);
  }
  function upload(paths: string[]) {
    const to = path;
    const there = paths.map((p) => p.split(/[\\/]/).pop() ?? "").filter((n) => entries.some((e) => e.name === n));
    if (!there.length) return transfer(true, paths, to);
    ask = { kind: "replace", text: there.slice(0, 5).join(", ") + (there.length > 5 ? ` and ${there.length - 5} more` : ""), run: () => transfer(true, paths, to) };
  }
  async function pick(directory: boolean) {
    const p = await openDialog({ multiple: true, directory, title: directory ? "Upload folders" : "Upload files" });
    if (p) upload(Array.isArray(p) ? p : [p]);
  }
  const makeDir = () => (ask = { kind: "mkdir", text: "", run: (t) => sid && change(api.sftpMkdir(sid, join(path, t))) });
  function rename() {
    menu = null;
    const [f] = picked;
    if (picked.length === 1) ask = { kind: "rename", text: f.name, run: (t) => sid && t !== f.name && change(api.sftpRename(sid, join(path, f.name), join(path, t))) };
  }
  function remove() {
    menu = null;
    const paths = picked.map((e) => join(path, e.name));
    if (paths.length) ask = { kind: "delete", text: picked.length === 1 ? picked[0].name : `${picked.length} items`, run: () => sid && change(api.sftpDelete(sid, paths)) };
  }
  function answer(e: Event) {
    e.preventDefault();
    if (!ask) return;
    const text = ask.text.trim();
    if ((ask.kind === "mkdir" || ask.kind === "rename") && (!text || text.includes("/"))) return;
    const run = ask.run;
    ask = null;
    run(text);
    el.focus();
  }
  function onkey(e: KeyboardEvent) {
    if (ask || (e.target as HTMLElement).closest("input")) return;
    if (e.key === "Delete") remove();
    else if (e.key === "F2") rename();
    else if (e.key === "F5") refresh();
    else if (e.key === "Backspace") go(parent(path));
    else if (e.key === "Enter" && picked.length === 1 && !(e.target as HTMLElement).closest("button")) enter(picked[0]);
    else if (e.key === "Escape") { menu = null; sel.clear(); }
    else if (e.key.toLowerCase() === "a" && (e.ctrlKey || e.metaKey) && !e.shiftKey) for (const r of rows) sel.add(r.name);
    else return;
    e.preventDefault();
    e.stopPropagation();
  }
  function openMenu(e: MouseEvent, f: FileEntry) {
    e.preventDefault(); e.stopPropagation();
    if (!sel.has(f.name)) { sel.clear(); sel.add(f.name); anchor = f.name; }
    menu = { x: Math.min(e.clientX, innerWidth - 190), y: Math.min(e.clientY, innerHeight - 170) };
  }

  $effect(() => { if (active) requestAnimationFrame(() => { if (!el?.contains(document.activeElement)) el?.focus(); }); });

  onMount(() => {
    connect();
    const stops: Promise<() => void>[] = [];
    if (isTauri()) {
      stops.push(listen<{ transfer: string; name: string; done: number; total: number }>("sftp-progress", ({ payload: p }) => {
        const t = transfers.find((x) => x.id === p.transfer);
        if (t) Object.assign(t, { name: p.name, done: p.done, total: p.total });
      }));
      stops.push(getCurrentWebview().onDragDropEvent(({ payload: p }) => {
        if (p.type === "leave" || !visible || !sid) { over = false; return; }
        const at = document.elementFromPoint(p.position.x / devicePixelRatio, p.position.y / devicePixelRatio);
        const inside = !!at && el.contains(at);
        over = inside && p.type !== "drop";
        if (inside && p.type === "drop" && !ask) upload(p.paths);
      }));
    }
    return () => {
      gone = true;
      for (const s of stops) s.then((stop) => stop());
      for (const t of transfers) if (t.state === "running") api.sftpCancel(t.id);
      if (sid) api.sftpClose(sid);
    };
  });
</script>

<svelte:window onclick={() => (menu = null)} onblur={() => (menu = null)} />
<!-- svelte-ignore a11y_no_noninteractive_tabindex, a11y_no_noninteractive_element_interactions -->
<div class={["files", { over }]} bind:this={el} tabindex="0" role="region" aria-label="Files on {host.label}" onkeydown={onkey}>
  <div class="bar">
    <button class="b" title="Up (Backspace)" disabled={!sid || path === "/"} onclick={() => go(parent(path))}><Icon name="up" size={14} /></button>
    <button class="b" title="Home folder" disabled={!sid} onclick={() => go(home)}><Icon name="home" size={14} /></button>
    <button class="b" title="Refresh (F5)" disabled={!sid} onclick={refresh}><Icon name="sync" size={14} /></button>
    <input class="path" aria-label="Folder" bind:value={typed} disabled={!sid} spellcheck="false"
           onkeydown={(e) => { if (e.key === "Enter") go(typed); if (e.key === "Escape") typed = path; }} />
    <button class="b" title="New folder" disabled={!sid} onclick={makeDir}><Icon name="plus" size={14} /></button>
    <button class="b text" title="Upload files here (or drop them on the list)" disabled={!sid} onclick={() => pick(false)}>↑ Files</button>
    <button class="b text" title="Upload folders here" disabled={!sid} onclick={() => pick(true)}>↑ Folder</button>
    <button class="b text" title="Download what is selected" disabled={!picked.length} onclick={download}>↓ Download</button>
    <label class="b"><input type="checkbox" bind:checked={hiddenToo} />Hidden</label>
  </div>
  {#if error}
    <div class="err">{error}{#if !sid}<button class="ghost" onclick={connect}>Connect again</button>{/if}</div>
  {/if}
  {#if sid || busy}
    <div class="scroll" role="presentation" onclick={(e) => { if (!(e.target as HTMLElement).closest("tr")) sel.clear(); }}>
      <table class={{ busy }}>
        <thead><tr>
          <th><button onclick={() => sort("name")}>Name{sortBy === "name" ? (down ? " ↓" : " ↑") : ""}</button></th>
          <th class="num"><button onclick={() => sort("size")}>Size{sortBy === "size" ? (down ? " ↓" : " ↑") : ""}</button></th>
          <th><button onclick={() => sort("mtime")}>Changed{sortBy === "mtime" ? (down ? " ↓" : " ↑") : ""}</button></th>
          <th>Rights</th>
        </tr></thead>
        <tbody>
          {#each rows as f (f.name)}
            <tr class={{ picked: sel.has(f.name) }} onclick={(e) => click(e, f)} ondblclick={() => enter(f)} oncontextmenu={(e) => openMenu(e, f)}>
              <td class="name" title={f.name}><Icon name={f.dir ? "folder" : "file"} size={14} />{f.name}{f.kind === "link" ? " ↗" : ""}</td>
              <td class="num">{f.dir ? "" : size(f.size)}</td>
              <td class="dim">{f.mtime ? new Date(f.mtime * 1000).toLocaleString([], { dateStyle: "short", timeStyle: "short" }) : ""}</td>
              <td class="dim mono">{mode(f.mode)}</td>
            </tr>
          {/each}
        </tbody>
      </table>
      {#if busy && !entries.length}<p class="none">{sid ? "Loading…" : `Connecting to ${host.label}…`}</p>
      {:else if !rows.length && !error}<p class="none">This folder is empty</p>{/if}
    </div>
  {/if}

  {#if transfers.length}
    <div class="transfers">
      {#each transfers as t (t.id)}
        <div class={["t", t.state]}>
          <span class="t-title" title={t.name}>{t.title}</span>
          {#if t.state === "running"}
            <progress max={t.total || 1} value={t.total ? t.done : undefined}></progress>
            <span class="dim">{size(t.done)}{t.total ? ` of ${size(t.total)}` : ""}</span>
            <button class="b" title="Cancel" onclick={() => api.sftpCancel(t.id)}>×</button>
          {:else}
            <span class="t-note" title={t.note}>{t.note}</span>
            <button class="b" title="Hide" onclick={() => dismiss(t.id)}>×</button>
          {/if}
        </div>
      {/each}
    </div>
  {/if}

  {#if over}<div class="drop">Drop to upload to {path}</div>{/if}

  {#if ask}
    <div class="ask">
      <form onsubmit={answer}>
        {#if ask.kind === "mkdir" || ask.kind === "rename"}
          <label>{ask.kind === "mkdir" ? "New folder" : "New name"}
            <input bind:value={ask.text} {@attach focusNow} spellcheck="false" onkeydown={(e) => { if (e.key === "Escape") { e.stopPropagation(); ask = null; } }} /></label>
        {:else if ask.kind === "delete"}
          <p>Delete <b>{ask.text}</b> on {host.label}? Folders go with everything in them. This cannot be undone.</p>
        {:else}
          <p>Already on {host.label}: <b>{ask.text}</b>. Files with the same name will be replaced.</p>
        {/if}
        <div class="row">
          <button type="button" class="ghost" {@attach ask.kind === "delete" || ask.kind === "replace" ? focusNow : undefined} onclick={() => { ask = null; el.focus(); }}>Cancel</button>
          <button type="submit" class={ask.kind === "delete" ? "danger" : "primary"}>{{ mkdir: "Create", rename: "Rename", delete: "Delete", replace: "Replace" }[ask.kind]}</button>
        </div>
      </form>
    </div>
  {/if}
</div>

{#if menu}
  <div class="menu" role="menu" tabindex="-1" style:left="{menu.x}px" style:top="{menu.y}px">
    {#if picked.length === 1 && picked[0].dir}<button role="menuitem" onclick={() => enter(picked[0])}>Open</button>{/if}
    <button role="menuitem" onclick={download}>↓ Download…</button>
    {#if picked.length === 1}
      <button role="menuitem" onclick={rename}>Rename…</button>
      <button role="menuitem" onclick={() => navigator.clipboard.writeText(join(path, picked[0].name)).catch(() => {})}>Copy path</button>
    {/if}
    <hr />
    <button role="menuitem" class="red" onclick={remove}>Delete{picked.length > 1 ? ` ${picked.length}` : ""}…</button>
  </div>
{/if}

<style>
  .files { position: absolute; inset: 0; display: flex; flex-direction: column; background: var(--bg); outline: none; font-size: 13px; container-type: inline-size; }
  .bar { display: flex; align-items: center; flex-wrap: wrap; gap: 4px; padding: 6px 8px; border-bottom: 1px solid var(--line); background: var(--panel); }
  .b { display: inline-flex; align-items: center; gap: 5px; background: transparent; border: 0; border-radius: 6px; padding: 5px 7px; color: var(--muted); font-size: 12px; white-space: nowrap; }
  .b:hover:not(:disabled) { background: var(--hover2); color: var(--text); }
  .b:disabled { opacity: .4; cursor: default; }
  .b input { margin: 0; accent-color: var(--accent); }
  .path { flex: 1 1 160px; min-width: 0; padding: 5px 8px; font-family: "JetBrains Mono", monospace; font-size: 12px; }
  .err { display: flex; align-items: center; gap: 12px; padding: 8px 12px; color: #eb5757; font-size: 12px; white-space: pre-wrap; overflow-wrap: anywhere; }
  .err .ghost { color: var(--text); flex: none; }
  .scroll { flex: 1; min-height: 0; overflow: auto; }
  table { width: 100%; border-collapse: collapse; }
  table.busy { opacity: .6; }
  th { position: sticky; top: 0; background: var(--bg); text-align: left; font-size: 11px; font-weight: 600; color: var(--faint); padding: 5px 10px; border-bottom: 1px solid var(--line); }
  th button { background: none; border: 0; padding: 0; font-weight: 600; }
  td { padding: 4px 10px; white-space: nowrap; user-select: none; }
  tr:hover td { background: var(--hover); }
  tr.picked td { background: var(--tint); }
  .name { max-width: 0; width: 100%; overflow: hidden; text-overflow: ellipsis; }
  .name :global(svg) { vertical-align: -2px; margin-right: 8px; color: var(--faint); }
  .num { text-align: right; font-variant-numeric: tabular-nums; }
  .dim { color: var(--faint); font-size: 12px; }
  .mono { font-family: monospace; }
  @container (max-width: 520px) { th:nth-child(n + 3), td:nth-child(n + 3) { display: none; } }
  .none { padding: 24px; text-align: center; color: var(--faint); margin: 0; }
  .transfers { border-top: 1px solid var(--line); background: var(--panel); max-height: 30%; overflow-y: auto; padding: 4px 8px; flex: none; }
  .t { display: flex; align-items: center; gap: 8px; padding: 3px 0; font-size: 12px; }
  .t-title { flex: 0 1 auto; max-width: 40%; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .t-note { flex: 1; min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; color: var(--faint); }
  .t.failed .t-note { color: #eb5757; }
  .t.done .t-title { color: #27ae60; }
  progress { flex: 1; min-width: 40px; height: 6px; accent-color: var(--accent); }
  .drop { position: absolute; inset: 6px; display: grid; place-items: center; border: 2px dashed var(--accent); border-radius: 10px; background: var(--tint); pointer-events: none; font-weight: 600; }
  .ask { position: absolute; inset: 0; background: #0006; display: flex; justify-content: center; align-items: flex-start; padding-top: 60px; z-index: 5; }
  .ask form { width: min(380px, 90%); background: var(--panel2); border: 1px solid var(--line); border-radius: 10px; padding: 14px; display: flex; flex-direction: column; gap: 12px; box-shadow: 0 20px 50px var(--shadow); }
  .ask label { display: flex; flex-direction: column; gap: 6px; font-size: 12px; color: var(--muted); }
  .ask p { margin: 0; line-height: 1.5; overflow-wrap: anywhere; }
  .row { display: flex; justify-content: flex-end; gap: 8px; }
  .menu { position: fixed; z-index: 50; min-width: 170px; background: var(--panel2); border: 1px solid var(--line); border-radius: 8px; padding: 4px; box-shadow: 0 10px 30px var(--shadow); display: flex; flex-direction: column; }
  .menu button { background: transparent; border: 0; text-align: left; padding: 7px 10px; border-radius: 6px; }
  .menu button:hover { background: var(--hover2); }
  .menu .red { color: #eb5757; }
  .menu hr { border: 0; border-top: 1px solid var(--line); margin: 4px 2px; }
</style>
