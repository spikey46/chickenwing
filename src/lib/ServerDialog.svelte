<!-- ChickenWing - optional connection to a ChickenWing Server (shared hosts for a team).
     SPDX-License-Identifier: GPL-3.0-or-later -->
<script lang="ts">
  import { api, type ServerLink, type Store } from "./api";

  let { link, onstore, onsync, say, onclose }: {
    link: ServerLink | null;
    onstore: (s: Store) => void;
    onsync: () => Promise<void>;
    say: (m: string) => void;
    onclose: () => void;
  } = $props();

  let url = $state(""), email = $state(""), password = $state(""), code = $state("");
  let needCode = $state(false), busy = $state(false), error = $state("");

  async function connect(e: Event) {
    e.preventDefault();
    busy = true; error = "";
    try {
      const r = await api.serverConnect(url, email, password, code);
      onstore(r.store);
      say(`Connected: ${r.hosts} shared hosts${r.refused ? `, ${r.refused} unsafe entries refused` : ""}`);
      onclose();
    } catch (err) {
      error = `${err}`;
      needCode ||= error.includes("2FA");
    }
    busy = false;
  }
  async function sync() { busy = true; await onsync(); busy = false; }
  async function disconnect() {
    busy = true;
    try { onstore(await api.serverDisconnect()); say("Disconnected: shared hosts removed from this computer"); onclose(); }
    catch (err) { error = `${err}`; }
    busy = false;
  }
</script>

<svelte:window onkeydown={(e) => e.key === "Escape" && onclose()} />
<div class="backdrop" role="presentation" onclick={onclose}></div>
<div class="sheet">
  <h2>Server</h2>
  {#if link}
    <p>Signed in as <b>{link.email}</b><br /><span class="note">{link.url}</span></p>
    <p class="note">{link.synced ? `Last synced ${new Date(link.synced * 1000).toLocaleString()}` : "Not synced yet"}. Shared hosts stay usable when the server is unreachable.</p>
    {#if error}<p class="err">{error}</p>{/if}
    <div class="actions">
      <button class="ghost" disabled={busy} onclick={disconnect}>Disconnect</button>
      <span class="spacer"></span>
      <button class="ghost" onclick={onclose}>Close</button>
      <button class="primary" disabled={busy} onclick={sync}>Sync now</button>
    </div>
  {:else}
    <p class="note">Optional: a <a href="https://github.com/spikey46/chickenwing-server" target="_blank" rel="noreferrer">ChickenWing Server</a> shares hosts with a team. Your own hosts stay on this computer, and passwords and keys never go to the server.</p>
    <form onsubmit={connect}>
      <!-- svelte-ignore a11y_autofocus -->
      <label>Server <input bind:value={url} placeholder="ssh.example.org" required autofocus /></label>
      <label>E-mail <input type="email" bind:value={email} required /></label>
      <label>Password <input type="password" bind:value={password} required /></label>
      {#if needCode}<label>2FA code <input bind:value={code} autocomplete="one-time-code" /></label>{/if}
      {#if error}<p class="err">{error}</p>{/if}
      <div class="actions">
        <span class="spacer"></span>
        <button type="button" class="ghost" onclick={onclose}>Cancel</button>
        <button type="submit" class="primary" disabled={busy}>{busy ? "Connecting…" : "Connect"}</button>
      </div>
    </form>
  {/if}
</div>

<style>
  .backdrop { position: fixed; inset: 0; background: #0009; z-index: 10; }
  .sheet {
    position: fixed; z-index: 11; top: 0; right: 0; bottom: 0; width: min(440px, 100vw);
    background: var(--panel); border-left: 1px solid var(--line); padding: 22px 24px;
    display: flex; flex-direction: column; gap: 12px; overflow-y: auto; box-shadow: -20px 0 40px var(--shadow);
  }
  h2 { margin: 0; font-size: 18px; }
  p { margin: 0; }
  form { display: flex; flex-direction: column; gap: 12px; }
  label { display: flex; flex-direction: column; gap: 5px; font-size: 12px; color: var(--muted); }
  .note { font-size: 12px; color: var(--faint); line-height: 1.5; }
  .err { color: #eb5757; font-size: 12px; }
  .actions { display: flex; gap: 8px; padding-top: 10px; }
  .spacer { flex: 1; }
</style>
