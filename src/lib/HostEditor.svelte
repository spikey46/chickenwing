<!-- ChickenWing - add / edit a host.
     SPDX-License-Identifier: GPL-3.0-or-later -->
<script lang="ts">
  import { untrack } from "svelte";
  import { api, effective, groupChain, groupTree, loginOf, vpnOf, type Group, type Host, type Login, type Vpn } from "./api";

  let {
    host,
    groups,
    logins = [],
    vpns = [],
    isNew = false,
    server = null,
    toServer = false,
    onsave,
    oncancel,
    ondelete,
  }: {
    host: Host;
    groups: Group[];
    logins?: Login[];
    vpns?: Vpn[];
    isNew?: boolean;
    server?: string | null; // address of the connected server
    toServer?: boolean; // where a new host goes by default
    onsave: (h: Host, newGroupName: string, shared: boolean) => void;
    oncancel: () => void;
    ondelete: ((h: Host) => void) | null;
  } = $props();

  // edit a copy, taken once when the editor opens (it is re-mounted per host)
  let h = $state<Host>(untrack(() => structuredClone($state.snapshot(host)) as Host));
  let tags = $state(h.tags.join(", "));
  let extra = $state(h.extra_args.join(" "));
  let port = $state(h.port ? String(h.port) : "");
  let newGroup = $state("");
  let preview = $state("");
  // only a new host can be sent to the server; each place offers its own groups
  let shared = $state(untrack(() => toServer));
  const choices = $derived(groupTree(groups).filter(({ g }) => (shared ? g.remote && g.editable : h.remote ? g.id === host.group || (g.remote && g.editable) : !g.remote || g.id === host.group)));
  // a shared host: what the server keeps can be changed only with the permission to
  const locked = $derived(!!h.remote && !h.editable);
  const onServer = $derived(shared || !!h.remote);
  function moveTo(on: boolean) {
    shared = on;
    h.group = on ? (groups.find((g) => g.remote && g.editable)?.id ?? "__new__") : null;
  }
  // the selected group's defaults, shown as placeholders ("inherited")
  const chain = $derived(groupChain(h.group, groups));
  // nearest group in the chain that sets a value, like the backend
  // what the host would get if its own fields were empty (groups + logins), for the placeholders
  const grp = $derived(effective({ ...h, user: "", port: null, identity: "", jump: "", extra_args: [] } as Host, groups, logins));
  const inheritedLogin = $derived(loginOf({ login: null, group: h.group }, groups, logins).login);
  const inheritedVpn = $derived(vpnOf({ vpn: null, group: h.group }, groups, vpns));
  const from = (v: string | number | null | undefined, fallback: string) => (v ? `${v} (from group)` : fallback);

  $effect(() => {
    const p = { ...$state.snapshot(h), port: parseInt(port) || null, extra_args: extra.split(/\s+/).filter(Boolean) } as Host;
    if (!p.address) { preview = ""; return; }
    api.sshCommand(p, $state.snapshot(groups) as Group[], $state.snapshot(logins) as Login[]).then((c) => (preview = c));
  });

  function submit(e: Event) {
    e.preventDefault();
    if (!h.address.trim()) return;
    const out: Host = {
      ...$state.snapshot(h),
      label: h.label.trim() || h.address.trim(),
      address: h.address.trim(),
      user: h.user.trim(),
      identity: (h.identity ?? "").trim(),
      jump: (h.jump ?? "").trim(),
      port: parseInt(port) || null,
      tags: tags.split(",").map((t) => t.trim()).filter(Boolean),
      extra_args: extra.split(/\s+/).filter(Boolean),
    } as Host;
    if (shared) { out.identity = ""; out.extra_args = []; } // these stay on one computer
    onsave(out, h.group === "__new__" ? newGroup.trim() : "", shared);
  }
</script>

<div class="backdrop" role="presentation" onclick={oncancel}></div>
<form class="sheet" onsubmit={submit}>
  <h2>{host.address ? "Edit host" : "New host"}</h2>

  {#if isNew && server}
    <label>Save to
      <select value={shared} onchange={(e) => moveTo(e.currentTarget.value === "true")}>
        <option value={false}>This computer</option>
        <option value={true}>Server · {server} (shared with your team)</option>
      </select>
    </label>
  {/if}

  {#if h.remote}<p class="shared">{locked ? "Shared from the server: only your login and VPN can be changed here." : "Shared from the server: a change here is a change for everyone who sees this host. The login and VPN are only yours."}</p>{/if}
  <fieldset disabled={locked}>
  <label>Address <span class="hint">alias from ~/.ssh/config, hostname or IP</span>
    <!-- svelte-ignore a11y_autofocus -->
    <input bind:value={h.address} placeholder="web-01 or 10.0.0.5" autofocus required />
  </label>
  <label>Label
    <input bind:value={h.label} placeholder="shown on the card (defaults to the address)" />
  </label>
  <div class="row">
    <label>User <span class="hint">empty = group, then ssh config</span>
      <input bind:value={h.user} placeholder={from(grp?.user, "(ssh config)")} />
    </label>
    <label class="narrow">Port
      <input bind:value={port} inputmode="numeric" placeholder={grp?.port ? String(grp.port) : "22"} />
    </label>
  </div>
  </fieldset>
  <label>Login <span class="hint">saved user / key / password</span>
    <select bind:value={h.login}>
      <option value={null}>{inheritedLogin ? `— from group: ${inheritedLogin.name} —` : "— none —"}</option>
      {#each logins as l (l.id)}<option value={l.id}>{l.name}{l.user ? ` (${l.user})` : ""}{l.has_password ? " 🔒" : ""}</option>{/each}
    </select>
  </label>
  {#if vpns.length}
    <label>VPN <span class="hint">WireGuard inside ChickenWing, only for this session</span>
      <select bind:value={h.vpn}>
        <option value={null}>{inheritedVpn ? `— from group: ${inheritedVpn.name} —` : "— none —"}</option>
        {#each vpns as v (v.id)}<option value={v.id}>{v.name}</option>{/each}
      </select>
    </label>
  {/if}
  <fieldset disabled={locked}>
  {#if !onServer}
    <label>Key / certificate <span class="hint">-i</span>
      <input bind:value={h.identity} placeholder={from(grp?.identity, "(ssh config)")} />
    </label>
  {/if}
  <label>Jump host <span class="hint">-J</span>
    <input bind:value={h.jump} placeholder={from(grp?.jump, "(none)")} />
  </label>
  <label>Group
    <select bind:value={h.group}>
      {#if !onServer}<option value={null}>— none —</option>{/if}
      {#each choices as { g, depth } (g.id)}<option value={g.id}>{"\u00a0\u00a0".repeat(depth)}{g.name}</option>{/each}
      {#if !h.remote}<option value="__new__">+ new group…</option>{/if}
    </select>
  </label>
  {#if h.group === "__new__"}
    <label>New group name <input bind:value={newGroup} required /></label>
  {/if}
  <label>Tags <span class="hint">comma separated</span>
    <input bind:value={tags} placeholder="prod, db" />
  </label>
  {#if !onServer}
    <label>Extra ssh arguments {#if grp?.extra_args?.length}<span class="hint">group adds: {grp.extra_args.join(" ")}</span>{/if}
      <input bind:value={extra} placeholder="-A" />
    </label>
  {/if}
  <label>Notes
    <textarea bind:value={h.notes} rows="3"></textarea>
  </label>

  </fieldset>

  {#if preview}<code class="preview">$ {preview}</code>{/if}

  <div class="actions">
    {#if ondelete && !locked}
      <button type="button" class="danger" onclick={() => ondelete?.(host)}>Delete</button>
    {/if}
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
  fieldset:disabled input, fieldset:disabled select, fieldset:disabled textarea { opacity: .6; }
  .shared { margin: 0; font-size: 12px; color: var(--accent); }
  label { display: flex; flex-direction: column; gap: 5px; font-size: 12px; color: var(--muted); }
  .hint { color: var(--faint); font-size: 11px; }
  .row { display: flex; align-items: flex-end; gap: 10px; }
  .row label { flex: 1; min-width: 0; }
  .row .narrow { flex: 0 0 90px; }
  .preview { font-size: 12px; background: var(--bg); padding: 8px 10px; border-radius: 6px; color: var(--accent); word-break: break-all; }
  .actions { display: flex; gap: 8px; margin-top: auto; padding-top: 10px; }
  .spacer { flex: 1; }
</style>
