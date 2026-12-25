<!-- ChickenWing - edit a group and its login defaults (inherited by its hosts).
     SPDX-License-Identifier: GPL-3.0-or-later -->
<script lang="ts">
  import { untrack } from "svelte";
  import { groupTree, subtree, type Group, type Login, type Vpn } from "./api";

  let { group, groups, logins, vpns = [], hostCount, onsave, oncancel }: {
    vpns?: Vpn[];
    group: Group;
    groups: Group[];
    logins: Login[];
    hostCount: number;
    onsave: (g: Group) => void;
    oncancel: () => void;
  } = $props();

  const colors = ["#f2994a", "#56ccf2", "#6fcf97", "#bb6bd9", "#eb5757", "#f2c94c", "#2f80ed", "#27ae60", "#9b51e0", "#e07b28"];
  let g = $state<Group>(untrack(() => structuredClone($state.snapshot(group)) as Group));
  let port = $state(untrack(() => (group.port ? String(group.port) : "")));
  // a group cannot move below itself
  const parents = $derived.by(() => {
    const no = subtree(group.id, groups);
    return groupTree(groups).filter((x) => !no.has(x.g.id));
  });
  let extra = $state(untrack(() => (group.extra_args ?? []).join(" ")));

  function submit(e: Event) {
    e.preventDefault();
    if (!g.name.trim()) return;
    onsave({
      ...$state.snapshot(g),
      name: g.name.trim(),
      user: g.user.trim(),
      identity: g.identity.trim(),
      jump: g.jump.trim(),
      port: parseInt(port) || null,
      extra_args: extra.split(/\s+/).filter(Boolean),
    } as Group);
  }
</script>

<div class="backdrop" role="presentation" onclick={oncancel}></div>
<form class="sheet" onsubmit={submit}>
  <h2>{group.name ? "Edit group" : "New group"}</h2>

  {#if g.remote}<p class="shared">Shared from the server: only your login and VPN can be changed here.</p>{/if}
  <fieldset disabled={g.remote}>
  <label>Name
    <!-- svelte-ignore a11y_autofocus -->
    <input bind:value={g.name} required autofocus />
  </label>
  <label>Inside <span class="hint">move the group (with its hosts and subgroups) under another one</span>
    <select bind:value={g.parent}>
      <option value={null}>— top level —</option>
      {#each parents as { g: p, depth } (p.id)}
        <option value={p.id}>{"\u00a0\u00a0".repeat(depth)}{p.name}</option>
      {/each}
    </select>
  </label>
  <div class="colors">
    {#each colors as c}
      <button type="button" class={["c", { on: g.color === c }]} style:background={c} title={c} aria-label={c}
              onclick={() => (g.color = c)}></button>
    {/each}
  </div>

  <h3>Login defaults <span class="hint">used by its {hostCount} hosts when their own field is empty</span></h3>
  </fieldset>
  <label>Login <span class="hint">saved user / key / password (🔑 Logins in the sidebar)</span>
    <select bind:value={g.login}>
      <option value={null}>— none / from parent group —</option>
      {#each logins as l (l.id)}<option value={l.id}>{l.name}{l.user ? ` (${l.user})` : ""}{l.has_password ? " 🔒" : ""}</option>{/each}
    </select>
  </label>
  {#if vpns.length}
    <label>VPN <span class="hint">WireGuard inside ChickenWing, only for the sessions of this group</span>
      <select bind:value={g.vpn}>
        <option value={null}>— none / from parent group —</option>
        {#each vpns as v (v.id)}<option value={v.id}>{v.name}</option>{/each}
      </select>
    </label>
  {/if}
  <fieldset disabled={g.remote}>
  <div class="row">
    <label>User <input bind:value={g.user} placeholder="(ssh config)" /></label>
    <label class="narrow">Port <input bind:value={port} inputmode="numeric" placeholder="22" /></label>
  </div>
  <label>Key / certificate <span class="hint">passed as -i</span>
    <input bind:value={g.identity} placeholder="~/.ssh/id_ed25519" />
  </label>
  <label>Jump host <span class="hint">passed as -J</span>
    <input bind:value={g.jump} placeholder="bastion.example.com" />
  </label>
  <label>Extra ssh arguments <span class="hint">before the host's own</span>
    <input bind:value={extra} placeholder="-A -o ServerAliveInterval=30" />
  </label>
  </fieldset>
  <p class="note">A host's own value wins; empty everywhere = your <code>~/.ssh/config</code> decides. Passwords live only in saved logins, in your system keyring.</p>

  <div class="actions">
    <span class="spacer"></span>
    <button type="button" class="ghost" onclick={oncancel}>Cancel</button>
    <button type="submit" class="primary">Save</button>
  </div>
</form>

<style>
  .backdrop { position: fixed; inset: 0; background: #0009; z-index: 10; }
  .sheet {
    position: fixed; z-index: 11; top: 0; right: 0; bottom: 0; width: min(440px, 100vw);
    background: var(--panel); border-left: 1px solid var(--line); padding: 22px 24px;
    display: flex; flex-direction: column; gap: 12px; overflow-y: auto;
    box-shadow: -20px 0 40px var(--shadow);
  }
  h2 { margin: 0 0 4px; font-size: 18px; }
  fieldset { display: contents; }
  fieldset:disabled input, fieldset:disabled select, fieldset:disabled .c { opacity: .6; }
  .shared { margin: 0; font-size: 12px; color: var(--accent); }
  h3 { margin: 8px 0 0; font-size: 13px; display: flex; flex-direction: column; gap: 3px; }
  label { display: flex; flex-direction: column; gap: 5px; font-size: 12px; color: var(--muted); }
  .hint { color: var(--faint); font-size: 11px; font-weight: 400; }
  .row { display: flex; gap: 10px; }
  .row label { flex: 1; min-width: 0; }
  .row .narrow { flex: 0 0 90px; }
  .colors { display: flex; gap: 6px; flex-wrap: wrap; }
  .c { width: 22px; height: 22px; border-radius: 50%; border: 2px solid transparent; padding: 0; cursor: pointer; }
  .c.on { border-color: var(--text); }
  .note { font-size: 11px; color: var(--faint); margin: 0; line-height: 1.5; }
  .actions { display: flex; gap: 8px; margin-top: auto; padding-top: 10px; }
  .spacer { flex: 1; }
</style>
