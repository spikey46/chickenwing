<!-- ChickenWing - WireGuard VPNs that run inside the app, picked on groups and hosts.
     The config, with its keys, goes straight to the OS keyring; the UI never reads it back.
     SPDX-License-Identifier: GPL-3.0-or-later -->
<script lang="ts">
  import { open as openDialog } from "@tauri-apps/plugin-dialog";
  import { api, type Store, type Vpn, type VpnStatus } from "./api";

  let { vpns, live, usage, onstore, onswitch, onrename, ondisconnect, onclose }: {
    vpns: Vpn[];
    /** The VPNs that are running now. */
    live: VpnStatus[];
    ondisconnect: (id: string) => void;
    usage: (id: string) => number;
    /** The store after a VPN was added or removed. */
    onstore: (s: Store) => void;
    onswitch: (id: string, on: boolean) => void;
    onrename: (id: string, name: string) => void;
    onclose: () => void;
  } = $props();

  let edit = $state<Vpn | null>(null);
  let error = $state("");

  const size = (n: number) => (n < 1024 ? `${n} B` : n < 1048576 ? `${(n / 1024).toFixed(0)} kB` : n < 1073741824 ? `${(n / 1048576).toFixed(1)} MB` : `${(n / 1073741824).toFixed(2)} GB`);
  const sessions = (n: number) => `${n} session${n === 1 ? "" : "s"}`;
  const statusOf = (id: string) => live.find((s) => s.id === id);
  const editLive = $derived(edit ? statusOf(edit.id) : undefined);

  async function add() {
    error = "";
    const path = await openDialog({ title: "WireGuard config", filters: [{ name: "WireGuard config", extensions: ["conf"] }, { name: "All files", extensions: ["*"] }] });
    if (typeof path !== "string") return;
    try { onstore(await api.wgImport(path)); } catch (e) { error = `${e}`; }
  }

  function save(e: Event) {
    e.preventDefault();
    if (!edit || !edit.name.trim()) return;
    onrename(edit.id, edit.name.trim());
    edit = null;
  }

  async function remove(v: Vpn) {
    try { onstore(await api.wgDelete(v.id)); edit = null; } catch (e) { error = `${e}`; }
  }
</script>

<div class="backdrop" role="presentation" onclick={onclose}></div>
<div class="sheet">
  <h2>VPNs</h2>
  <p class="note">A WireGuard VPN that runs inside ChickenWing. Pick it on a group or a host (Edit → VPN) and only
    those sessions go through it: the rest of your computer does not use it, and nothing is installed or changed
    in the system. It connects when the first session needs it.</p>

  {#if !edit}
    <div class="list">
      {#each vpns as v (v.id)}
        {const s = $derived(statusOf(v.id))}
        <div class={["item", { off: v.off }]}>
        <button class="row" onclick={() => { edit = { ...v }; error = ""; }}>
          <span class="name"><span class={["dot", { on: s?.connected, trying: s && !s.connected }]}></span>{v.name}</span>
          <span class="meta">{v.endpoint} · {v.address}</span>
          <span class="meta plain">{s ? (s.connected ? `Connected · ${sessions(s.sessions)} · ↓ ${size(s.rx)} ↑ ${size(s.tx)}` : "Connecting…") : v.off ? "Not used on this computer · hosts are connected to directly" : "Idle · connects when a session needs it"}</span>
          <span class="uses">{usage(v.id)} used</span>
        </button>
        <label class="switch" title={v.off ? "Switch the VPN on" : "Switch the VPN off on this computer, for example when you are at work: its hosts are then connected to directly"}>
          <input type="checkbox" role="switch" checked={!v.off} aria-label="Use {v.name}" onchange={(e) => onswitch(v.id, e.currentTarget.checked)} />
          {v.off ? "Off" : "On"}
        </label>
        </div>
      {:else}
        <p class="empty">No VPN yet. Import the .conf file you would give to the WireGuard app.</p>
      {/each}
    </div>
    {#if error}<p class="err">{error}</p>{/if}
    <div class="actions">
      <button class="primary" onclick={add}>＋ Import WireGuard config…</button>
      <span class="spacer"></span>
      <button class="ghost" onclick={onclose}>Close</button>
    </div>
  {:else}
    <form onsubmit={save}>
      <label>Name <span class="hint">shown in the pickers</span>
        <!-- svelte-ignore a11y_autofocus -->
        <input bind:value={edit.name} required autofocus />
      </label>
      <label>Endpoint <input value={edit.endpoint} readonly /></label>
      <label>Address in the VPN <input value={edit.address} readonly /></label>
      <div class="status">
        <span class={["dot", { on: editLive?.connected, trying: editLive && !editLive.connected }]}></span>
        <span>{editLive ? (editLive.connected ? `Connected · ${sessions(editLive.sessions)} · ↓ ${size(editLive.rx)} ↑ ${size(editLive.tx)}` : `Connecting… no answer from ${edit.endpoint} yet`) : edit.off ? "Switched off on this computer" : "Idle · connects when a session needs it"}</span>
        {#if editLive}
          <button type="button" class="ghost" title="Closes the tunnel now. It closes by itself a minute after its last session."
                  onclick={() => edit && ondisconnect(edit.id)}>{editLive.sessions ? `Disconnect (ends ${sessions(editLive.sessions)})` : "Disconnect"}</button>
        {/if}
      </div>
      <p class="note">With several peers, AllowedIPs decide which one a host is behind. To change the keys or the endpoint, delete this VPN and import the new config.
        Do not run the same config in the WireGuard app at the same time: the two would take the connection from each other.</p>
      {#if error}<p class="err">{error}</p>{/if}
      <div class="actions">
        <button type="button" class="danger" onclick={() => edit && remove(edit)}>Delete</button>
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
    position: fixed; z-index: 11; top: 0; right: 0; bottom: 0; width: min(460px, 100vw);
    background: var(--panel); border-left: 1px solid var(--line); padding: 22px 24px;
    display: flex; flex-direction: column; gap: 12px; overflow-y: auto; box-shadow: -20px 0 40px var(--shadow);
  }
  h2 { margin: 0; font-size: 18px; }
  form { display: flex; flex-direction: column; gap: 12px; flex: 1; }
  label { display: flex; flex-direction: column; gap: 5px; font-size: 12px; color: var(--muted); }
  .hint { color: var(--faint); font-size: 11px; }
  .note { font-size: 11px; color: var(--faint); margin: 0; line-height: 1.5; }
  .list { display: flex; flex-direction: column; gap: 6px; }
  .item { display: flex; align-items: center; gap: 10px; }
  .item .row { flex: 1; min-width: 0; }
  .item.off .row { opacity: .6; }
  .switch { flex-direction: row; align-items: center; gap: 6px; flex: 0 0 48px; cursor: pointer; }
  .row { display: grid; grid-template-columns: 1fr auto; gap: 2px 10px; text-align: left; background: var(--bg);
    border: 1px solid var(--line); border-radius: 8px; padding: 9px 12px; color: var(--text); cursor: pointer; }
  .row:hover { border-color: var(--accent); }
  .name { font-weight: 600; }
  .meta { grid-column: 1; font-size: 11px; color: var(--muted); font-family: monospace; }
  .meta.plain { font-family: inherit; color: var(--faint); }
  .dot { display: inline-block; width: 8px; height: 8px; border-radius: 50%; margin-right: 7px; background: var(--line); flex: none; }
  .dot.on { background: #27ae60; }
  .dot.trying { background: #f2c94c; }
  .status { display: flex; align-items: center; font-size: 12px; color: var(--muted); gap: 4px; }
  .status button { margin-left: auto; }
  .uses { grid-row: 1 / span 3; grid-column: 2; align-self: center; font-size: 11px; color: var(--faint); }
  .empty { color: var(--faint); font-size: 13px; }
  .err { color: #eb5757; font-size: 12px; margin: 0; }
  .actions { display: flex; gap: 8px; margin-top: auto; padding-top: 10px; }
  .spacer { flex: 1; }
</style>
