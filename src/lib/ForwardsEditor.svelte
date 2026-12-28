<!-- ChickenWing - port forwarding: a background ssh per forwarding, switched on and off here.
     SPDX-License-Identifier: GPL-3.0-or-later -->
<script lang="ts">
  import type { Forward, ForwardStatus, Host } from "./api";

  let { forwards, hosts, live, startHost = null, onsave, onstart, onstop, onopen, onclose }: {
    forwards: Forward[];
    hosts: Host[];
    /** The ones that are running, or failed. */
    live: ForwardStatus[];
    /** Opens with a new forwarding through this host. */
    startHost?: string | null;
    onsave: (f: Forward[]) => void;
    onstart: (f: Forward) => void;
    onstop: (id: string) => void;
    onopen: (url: string) => void;
    onclose: () => void;
  } = $props();

  type Draft = Omit<Forward, "port" | "target_port"> & { port: string; target_port: string };
  const draft = (f: Forward): Draft => ({ ...f, port: f.port ? String(f.port) : "", target_port: f.target_port ? String(f.target_port) : "" });
  const blank = (host: string): Draft => ({ id: crypto.randomUUID(), name: "", host, kind: "local", bind: "", port: "", target_host: "", target_port: "" });
  // svelte-ignore state_referenced_locally
  let edit = $state<Draft | null>(startHost ? blank(startHost) : null);
  let error = $state("");

  const known = $derived(forwards.some((f) => f.id === edit?.id));
  const sorted = $derived([...hosts].sort((a, b) => a.label.localeCompare(b.label, undefined, { numeric: true })));
  const statusOf = (id: string) => live.find((s) => s.id === id);
  const labelOf = (id: string) => hosts.find((h) => h.id === id)?.label ?? "?";
  const bindOf = (f: Forward) => f.bind || "127.0.0.1";
  const describe = (f: Forward) =>
    f.kind === "dynamic" ? `SOCKS proxy on ${bindOf(f)}:${f.port} → ${labelOf(f.host)}`
    : f.kind === "local" ? `${bindOf(f)}:${f.port} → ${f.target_host || "127.0.0.1"}:${f.target_port} through ${labelOf(f.host)}`
    : `${labelOf(f.host)} ${bindOf(f)}:${f.port} → ${f.target_host || "127.0.0.1"}:${f.target_port} here`;

  const port = (s: string) => (/^\d+$/.test(s.trim()) && +s > 0 && +s < 65536 ? +s : 0);
  function save(e: Event) {
    e.preventDefault();
    if (!edit) return;
    const f: Forward = { ...edit, port: port(edit.port), target_port: edit.kind === "dynamic" ? 0 : port(edit.target_port),
      bind: edit.bind.trim(), target_host: edit.kind === "dynamic" ? "" : edit.target_host.trim(), name: edit.name.trim() };
    if (!f.port || (f.kind !== "dynamic" && !f.target_port)) { error = "Ports are numbers from 1 to 65535"; return; }
    if (!hosts.some((h) => h.id === f.host)) { error = "Pick a host"; return; }
    if (statusOf(f.id)) onstop(f.id); // what runs would not be what is shown
    onsave(known ? forwards.map((x) => (x.id === f.id ? f : x)) : [...forwards, f]);
    edit = null;
  }
  function remove() {
    if (!edit) return;
    onstop(edit.id);
    onsave(forwards.filter((f) => f.id !== edit!.id));
    edit = null;
  }
</script>

<svelte:window onkeydown={(e) => { if (e.key === "Escape") { if (edit) edit = null; else onclose(); } }} />
<div class="backdrop" role="presentation" onclick={onclose}></div>
<div class="sheet" role="dialog" aria-label="Port forwarding">
  <h2>Port forwarding</h2>
  <p class="note">Runs in the background, without a terminal, for as long as ChickenWing is open. It connects with the host's
    own login, jump host and VPN.</p>
  {#if !edit}
    <div class="list">
      {#each forwards as f (f.id)}
        {const s = $derived(statusOf(f.id))}
        <div class="item">
          <button class="row" disabled={f.remote} title={f.remote ? "Shared by the server, change it there" : "Edit"} onclick={() => { edit = draft(f); error = ""; }}>
            <span class="name"><span class={["dot", s?.state]}></span>{f.name || (f.kind === "dynamic" ? `SOCKS ${f.port}` : `Port ${f.port}`)}</span>
            <span class="meta">{describe(f)}{f.remote ? " · shared" : ""}</span>
          </button>
          {#if s?.state === "on" && f.kind === "local"}
            <button class="ghost" title="Open http://localhost:{f.port} in the browser" onclick={() => onopen(`http://localhost:${f.port}`)}>Open</button>
          {/if}
          {#if s && s.state !== "failed"}
            <button class="ghost" onclick={() => onstop(f.id)}>{s.state === "on" ? "Stop" : "Connecting… stop"}</button>
          {:else}
            <button class="primary" onclick={() => onstart(f)}>Start</button>
          {/if}
          {#if s?.state === "failed"}<p class="err">{s.error}</p>{/if}
        </div>
      {:else}
        <p class="note">Nothing yet. Example: reach a database that only the server can see at <code>localhost:5432</code>.</p>
      {/each}
    </div>
    <div class="actions">
      <button class="primary" disabled={!hosts.length} onclick={() => { edit = blank(sorted[0].id); error = ""; }}>＋ New forwarding</button>
      <span class="spacer"></span>
      <button class="ghost" onclick={onclose}>Close</button>
    </div>
  {:else}
    <form onsubmit={save}>
      <label>Kind
        <select bind:value={edit.kind}>
          <option value="local">Local (-L): a port here leads to the server's side</option>
          <option value="remote">Remote (-R): a port on the server leads here</option>
          <option value="dynamic">SOCKS proxy (-D): a browser goes out through the server</option>
        </select>
      </label>
      <label>Host
        <select bind:value={edit.host}>{#each sorted as h (h.id)}<option value={h.id}>{h.label}</option>{/each}</select>
      </label>
      <div class="pair">
        <label>{edit.kind === "remote" ? "Listen on the server" : "Listen here"} <span class="hint">empty = only that computer itself</span>
          <input bind:value={edit.bind} placeholder="127.0.0.1" /></label>
        <!-- svelte-ignore a11y_autofocus -->
        <label class="narrow">Port <input bind:value={edit.port} inputmode="numeric" placeholder="8080" required autofocus /></label>
      </div>
      {#if edit.kind !== "dynamic"}
        <div class="pair">
          <label>Target <span class="hint">as seen from {edit.kind === "local" ? "the server" : "this computer"}</span>
            <input bind:value={edit.target_host} placeholder="127.0.0.1" /></label>
          <label class="narrow">Port <input bind:value={edit.target_port} inputmode="numeric" placeholder="80" required /></label>
        </div>
      {/if}
      <label>Name <input bind:value={edit.name} placeholder="optional" /></label>
      {#if error}<p class="err">{error}</p>{/if}
      <div class="actions">
        {#if known}<button type="button" class="danger" onclick={remove}>Delete</button>{/if}
        <span class="spacer"></span>
        <button type="button" class="ghost" onclick={() => (edit = null)}>Back</button>
        <button type="submit" class="primary">Save</button>
      </div>
    </form>
  {/if}
</div>

<style>
  .backdrop { position: fixed; inset: 0; background: #0009; z-index: 10; }
  .sheet {
    position: fixed; z-index: 11; top: 0; right: 0; bottom: 0; width: min(500px, 100vw);
    background: var(--panel); border-left: 1px solid var(--line); padding: 22px 24px;
    display: flex; flex-direction: column; gap: 12px; overflow-y: auto; box-shadow: -20px 0 40px var(--shadow);
  }
  h2 { margin: 0; font-size: 18px; }
  form { display: flex; flex-direction: column; gap: 12px; flex: 1; }
  label { display: flex; flex-direction: column; gap: 5px; font-size: 12px; color: var(--muted); }
  .hint { color: var(--faint); font-size: 11px; }
  .pair { display: flex; align-items: flex-end; gap: 10px; }
  .pair label { flex: 1; min-width: 0; }
  .pair .narrow { flex: 0 0 90px; }
  .note { font-size: 12px; color: var(--faint); margin: 0; line-height: 1.5; }
  .list { display: flex; flex-direction: column; gap: 6px; }
  .item { display: flex; flex-wrap: wrap; align-items: center; gap: 6px; background: var(--bg); border: 1px solid var(--line); border-radius: 8px; padding: 8px 10px; }
  .row { flex: 1; min-width: 200px; display: flex; flex-direction: column; gap: 2px; text-align: left; background: transparent; border: 0; padding: 0; color: var(--text); }
  .row:disabled { opacity: 1; cursor: default; }
  .row:hover:enabled .name { color: var(--accent); }
  .name { font-weight: 600; }
  .meta { font-size: 11px; color: var(--muted); overflow-wrap: anywhere; }
  .dot { display: inline-block; width: 8px; height: 8px; border-radius: 50%; margin-right: 7px; background: var(--line); }
  .dot.on { background: #27ae60; }
  .dot.starting { background: #f2c94c; }
  .dot.failed { background: #eb5757; }
  .err { flex-basis: 100%; color: #eb5757; font-size: 12px; margin: 0; white-space: pre-wrap; overflow-wrap: anywhere; }
  .actions { display: flex; gap: 8px; margin-top: auto; padding-top: 10px; }
  .spacer { flex: 1; }
</style>
