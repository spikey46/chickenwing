<!-- ChickenWing - import preview: the hosts found in a file, as a table to check and pick from
     before anything is added. Hosts already in the list are shown but left out.
     SPDX-License-Identifier: GPL-3.0-or-later -->
<script lang="ts">
  import { untrack } from "svelte";
  import { SvelteSet } from "svelte/reactivity";
  import type { Candidate } from "./api";

  let { source, rows, sharedGroup, onimport, onclose }: {
    /** File name, for the title. */
    source: string;
    rows: Candidate[];
    /** One group for every row (ssh config): shown as an editable field instead of a column. */
    sharedGroup: boolean;
    onimport: (rows: Candidate[]) => void;
    onclose: () => void;
  } = $props();

  // the dialog is opened anew for every file: the starting picks are taken once
  const fresh = untrack(() => rows.map((_, i) => i).filter((i) => !rows[i].exists));
  const picked = new SvelteSet<number>(fresh);
  let group = $state(untrack(() => (sharedGroup ? (rows[0]?.group ?? "") : "")));
  let query = $state("");
  let showExisting = $state(false);

  const q = $derived(query.trim().toLowerCase());
  const visible = $derived(rows.map((r, i) => ({ r, i })).filter(({ r }) =>
    (showExisting || !r.exists) &&
    (!q || [r.label, r.address, r.hostname, r.user, r.config_user, r.group, ...r.tags].some((x) => x?.toLowerCase().includes(q)))));
  const existing = $derived(rows.length - fresh.length);
  const visibleFresh = $derived(visible.filter(({ r }) => !r.exists));
  const allOn = $derived(visibleFresh.length > 0 && visibleFresh.every(({ i }) => picked.has(i)));

  function toggleAll() {
    const on = !allOn;
    for (const { i } of visibleFresh) { if (on) picked.add(i); else picked.delete(i); }
  }

  function submit() {
    const out = rows.filter((_, i) => picked.has(i)).map((r) => (sharedGroup ? { ...r, group: group.trim() } : r));
    if (out.length) onimport(out);
  }
</script>

<svelte:window onkeydown={(e) => { if (e.key === "Escape") { e.stopPropagation(); onclose(); } }} />

<div class="backdrop" role="presentation" onclick={onclose}></div>
<div class="dialog" role="dialog" aria-modal="true" aria-labelledby="import-title">
  <header>
    <h2 id="import-title">Import from {source}</h2>
    <p class="sub">
      {rows.length} {rows.length === 1 ? "host" : "hosts"} found{#if existing} · {existing} already in your list{/if}
    </p>
  </header>

  {#if rows.length}
    <div class="bar">
      <!-- svelte-ignore a11y_autofocus -->
      <input class="filter" type="search" placeholder="Filter…" bind:value={query} autofocus />
      {#if sharedGroup}
        <label class="group">Into group <input bind:value={group} placeholder="Ungrouped" title="A/B makes a subgroup" /></label>
      {/if}
      {#if existing}
        <label class="check"><input type="checkbox" bind:checked={showExisting} /> Show the {existing} already added</label>
      {/if}
    </div>

    <div class="table-wrap">
      <table>
        <thead>
          <tr>
            <th class="pick"><input type="checkbox" checked={allOn} disabled={!visibleFresh.length} onchange={toggleAll} title="All / none" /></th>
            <th>Name</th>
            <th>Connects to</th>
            <th>User</th>
            <th>Port</th>
            {#if !sharedGroup}<th>Group</th><th>Tags</th>{/if}
          </tr>
        </thead>
        <tbody>
          {#each visible as { r, i } (i)}
            <tr class={{ off: r.exists || !picked.has(i) }} onclick={(e) => {
              if (r.exists || (e.target as HTMLElement).closest("input")) return;
              if (picked.has(i)) picked.delete(i); else picked.add(i);
            }}>
              <td class="pick">
                {#if r.exists}<span class="badge" title="A host with this address is already in your list">added</span>
                {:else}<input type="checkbox" checked={picked.has(i)} onchange={() => (picked.has(i) ? picked.delete(i) : picked.add(i))} />{/if}
              </td>
              <td class="name" title={r.label}>{r.label}</td>
              <td class="mono" title={r.hostname || r.address}>{r.hostname || r.address}</td>
              <td class="mono">{r.user || r.config_user}</td>
              <td class="mono">{r.port ?? ""}</td>
              {#if !sharedGroup}
                <td title={r.group}>{r.group.replaceAll("/", " › ")}</td>
                <td>{r.tags.join(", ")}</td>
              {/if}
            </tr>
          {:else}
            <tr><td class="none" colspan="7">No host matches “{query.trim()}”.</td></tr>
          {/each}
        </tbody>
      </table>
    </div>
    {#if rows[0]?.extra_args.length}
      <p class="note">These hosts connect with <code>{rows[0].extra_args.join(" ")}</code>, because their names are defined only in that file.</p>
    {/if}
  {:else}
    <p class="empty">No hosts in this file. An SSH config needs <code>Host name</code> blocks; a CSV needs a header row with a Hostname (or Host, Address, IP) column.</p>
  {/if}

  <footer>
    <span class="spacer"></span>
    <button class="ghost" onclick={onclose}>Cancel</button>
    <button class="primary" disabled={!picked.size} onclick={submit}>
      Import {picked.size} {picked.size === 1 ? "host" : "hosts"}
    </button>
  </footer>
</div>

<style>
  .backdrop { position: fixed; inset: 0; background: #0009; z-index: 20; }
  .dialog {
    position: fixed; z-index: 21; top: 50%; left: 50%; transform: translate(-50%, -50%);
    width: min(980px, 94vw); max-height: 86vh; display: flex; flex-direction: column; gap: 12px;
    background: var(--panel); border: 1px solid var(--line); border-radius: 12px; padding: 20px 22px;
    box-shadow: 0 24px 60px var(--shadow);
  }
  h2 { margin: 0; font-size: 18px; }
  .sub { margin: 4px 0 0; font-size: 12px; color: var(--muted); }
  .bar { display: flex; align-items: center; gap: 14px; flex-wrap: wrap; }
  .filter { flex: 1; min-width: 180px; padding: 7px 10px; border-radius: 7px; }
  .group { display: flex; align-items: center; gap: 8px; font-size: 12px; color: var(--muted); }
  .group input { width: 220px; padding: 7px 10px; border-radius: 7px; }
  .check { display: flex; align-items: center; gap: 6px; font-size: 12px; color: var(--muted); cursor: pointer; }
  .table-wrap { flex: 1; min-height: 120px; overflow: auto; border: 1px solid var(--line); border-radius: 8px; }
  table { width: 100%; border-collapse: collapse; font-size: 13px; }
  thead th { position: sticky; top: 0; z-index: 1; background: var(--panel2, var(--panel)); text-align: left;
    font-size: 11px; font-weight: 600; color: var(--muted); text-transform: uppercase; letter-spacing: .04em;
    padding: 8px 10px; border-bottom: 1px solid var(--line); }
  td { padding: 6px 10px; border-bottom: 1px solid var(--line); white-space: nowrap; overflow: hidden;
    text-overflow: ellipsis; max-width: 280px; }
  tbody tr { cursor: pointer; }
  tbody tr:hover { background: var(--tint); }
  tbody tr:last-child td { border-bottom: 0; }
  tr.off td:not(.pick) { color: var(--faint); }
  .pick { width: 54px; text-align: center; }
  .name { font-weight: 600; }
  .mono { font-family: monospace; font-size: 12px; }
  .badge { font-size: 10px; color: var(--faint); border: 1px solid var(--line); border-radius: 4px; padding: 1px 5px; }
  .none, .empty { color: var(--faint); font-size: 13px; text-align: center; padding: 18px; }
  .note { margin: 0; font-size: 11px; color: var(--faint); }
  footer { display: flex; gap: 8px; }
  .spacer { flex: 1; }
  button:disabled { opacity: .5; cursor: default; }
</style>
