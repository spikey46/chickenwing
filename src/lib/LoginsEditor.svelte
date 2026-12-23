<!-- ChickenWing - saved logins (user / key / password), picked on groups and hosts.
     Passwords go straight to the OS keyring; the UI never reads them back.
     SPDX-License-Identifier: GPL-3.0-or-later -->
<script lang="ts">
  import { api, newLogin, type Login } from "./api";

  let { logins, usage, onsave, onclose }: {
    logins: Login[];
    usage: (id: string) => number;
    onsave: (logins: Login[]) => void;
    onclose: () => void;
  } = $props();

  let edit = $state<Login | null>(null);
  let password = $state("");
  let clearPw = $state(false);
  let error = $state("");

  function start(l: Login | null) {
    edit = l ? { ...l } : newLogin();
    password = ""; clearPw = false; error = "";
  }

  async function save(e: Event) {
    e.preventDefault();
    if (!edit || !edit.name.trim()) return;
    const l: Login = { ...edit, name: edit.name.trim(), user: edit.user.trim(), identity: edit.identity.trim() };
    try {
      if (password) { await api.setPassword(l.id, password); l.has_password = true; }
      else if (clearPw) { await api.deletePassword(l.id); l.has_password = false; }
    } catch (err) {
      error = `Keyring: ${err}`;
      return;
    }
    password = "";
    const i = logins.findIndex((x) => x.id === l.id);
    onsave(i >= 0 ? logins.map((x) => (x.id === l.id ? l : x)) : [...logins, l]);
    edit = null;
  }

  async function remove(l: Login) {
    try { await api.deletePassword(l.id); } catch {}
    onsave(logins.filter((x) => x.id !== l.id));
    edit = null;
  }
</script>

<div class="backdrop" role="presentation" onclick={onclose}></div>
<div class="sheet">
  <h2>🔑 Saved logins</h2>
  <p class="note">Pick a login on a group or a host (Edit → Login); subgroups and hosts inherit it.
    Passwords are kept in your system keyring and typed in once, at the first password prompt.</p>

  {#if !edit}
    <div class="list">
      {#each logins as l (l.id)}
        <button class="row" onclick={() => start(l)}>
          <span class="name">{l.name}</span>
          <span class="meta">{l.user || "(ssh config user)"}{l.identity ? ` · ${l.identity}` : ""}{l.has_password ? " · 🔒 password" : ""}</span>
          <span class="uses">{usage(l.id)} used</span>
        </button>
      {:else}
        <p class="empty">No saved logins yet.</p>
      {/each}
    </div>
    <div class="actions">
      <button class="primary" onclick={() => start(null)}>＋ New login</button>
      <span class="spacer"></span>
      <button class="ghost" onclick={onclose}>Close</button>
    </div>
  {:else}
    <form onsubmit={save}>
      <label>Name <span class="hint">shown in the pickers</span>
        <!-- svelte-ignore a11y_autofocus -->
        <input bind:value={edit.name} placeholder="root on Proxmox" required autofocus />
      </label>
      <label>User <input bind:value={edit.user} placeholder="root" /></label>
      <label>Password <span class="hint">{edit.has_password ? "saved: leave empty to keep it" : "optional"}</span>
        <input type="password" bind:value={password} autocomplete="new-password"
               placeholder={edit.has_password ? "•••••••• (saved)" : ""} />
      </label>
      {#if edit.has_password && !password}
        <label class="check"><input type="checkbox" bind:checked={clearPw} /> Forget the saved password</label>
      {/if}
      <label>Key / certificate <span class="hint">passed as -i</span>
        <input bind:value={edit.identity} placeholder="~/.ssh/id_ed25519" />
      </label>
      {#if error}<p class="err">{error}</p>{/if}
      <div class="actions">
        {#if logins.some((x) => x.id === edit?.id)}
          <button type="button" class="danger" onclick={() => edit && remove(edit)}>Delete</button>
        {/if}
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
  label.check { flex-direction: row; align-items: center; gap: 8px; }
  .hint { color: var(--faint); font-size: 11px; }
  .note { font-size: 11px; color: var(--faint); margin: 0; line-height: 1.5; }
  .list { display: flex; flex-direction: column; gap: 6px; }
  .row { display: grid; grid-template-columns: 1fr auto; gap: 2px 10px; text-align: left; background: var(--bg);
    border: 1px solid var(--line); border-radius: 8px; padding: 9px 12px; color: var(--text); cursor: pointer; }
  .row:hover { border-color: var(--accent); }
  .name { font-weight: 600; }
  .meta { grid-column: 1; font-size: 11px; color: var(--muted); font-family: monospace; }
  .uses { grid-row: 1 / span 2; grid-column: 2; align-self: center; font-size: 11px; color: var(--faint); }
  .empty { color: var(--faint); font-size: 13px; }
  .err { color: #eb5757; font-size: 12px; margin: 0; }
  .actions { display: flex; gap: 8px; margin-top: auto; padding-top: 10px; }
  .spacer { flex: 1; }
</style>
