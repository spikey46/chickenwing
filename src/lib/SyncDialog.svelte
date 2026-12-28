<!-- ChickenWing - encrypted sync between your own computers, over WebDAV or git.
     SPDX-License-Identifier: GPL-3.0-or-later -->
<script lang="ts">
  import { api, type Store, type SyncLink } from "./api";

  let { link, busy, problem, onsetup, onsync, onstore, onclose }: {
    link: SyncLink | null;
    busy: boolean;
    /** Why the last sync failed. */
    problem: string;
    /** After a successful setup, with the first sync still to do. */
    onsetup: (s: Store) => void;
    onsync: () => void;
    onstore: (s: Store) => void;
    onclose: () => void;
  } = $props();

  let kind = $state<"webdav" | "git">("webdav");
  let url = $state(""), user = $state(""), password = $state(""), passphrase = $state(""), again = $state("");
  let working = $state(false), error = $state("");

  async function setup(e: Event) {
    e.preventDefault();
    if (passphrase !== again) { error = "The two passphrases are not the same"; return; }
    working = true; error = "";
    try { const [s] = await api.syncSetup(kind, url, kind === "webdav" ? user : "", kind === "webdav" ? password : "", passphrase); onsetup(s); }
    catch (err) { error = `${err}`; }
    working = false;
  }
  async function off() {
    try { onstore(await api.syncOff()); } catch (err) { error = `${err}`; }
  }
</script>

<svelte:window onkeydown={(e) => e.key === "Escape" && onclose()} />
<div class="backdrop" role="presentation" onclick={onclose}></div>
<div class="sheet" role="dialog" aria-label="Sync">
  <h2>Sync</h2>
  <p class="note">Keeps your hosts, groups, logins, snippets and port forwardings the same on your computers, through a file on WebDAV
    (Nextcloud and others) or in a git repository. The file is encrypted here, with your passphrase.</p>
  {#if link}
    <p>{link.kind === "git" ? "Git repository" : "WebDAV folder"}<br /><span class="note">{link.url}</span></p>
    <p class="note">{link.synced ? `Last synced ${new Date(link.synced * 1000).toLocaleString()}` : "Not synced yet"}. Syncs at start, after a change and every 10 minutes.</p>
    <p class="note">Not synced: saved passwords, the keys of VPNs, and the hosts of a ChickenWing Server. They stay on each computer.</p>
    {#if error || problem}<p class="err">{error || problem}</p>{/if}
    <div class="actions">
      <button class="ghost" disabled={busy} title="The hosts stay on this computer, the file stays where it is" onclick={off}>Stop syncing</button>
      <span class="spacer"></span>
      <button class="ghost" onclick={onclose}>Close</button>
      <button class="primary" disabled={busy} onclick={onsync}>{busy ? "Syncing…" : "Sync now"}</button>
    </div>
  {:else}
    <form onsubmit={setup}>
      <label>Place
        <select bind:value={kind}><option value="webdav">WebDAV folder</option><option value="git">Git repository</option></select>
      </label>
      {#if kind === "webdav"}
        <label>Address of the folder <span class="hint">it has to exist</span>
          <input bind:value={url} placeholder="https://cloud.example.org/remote.php/dav/files/me/ChickenWing" required /></label>
        <label>User <input bind:value={user} autocomplete="off" required /></label>
        <label>Password <span class="hint">better: an app password</span><input type="password" bind:value={password} autocomplete="new-password" required /></label>
      {:else}
        <label>Repository <span class="hint">uses your own git and its sign-in; a private one, on the branch chickenwing-sync</span>
          <input bind:value={url} placeholder="git@git.example.org:me/hosts.git" required /></label>
      {/if}
      <label>Passphrase <span class="hint">at least 12 characters, the same on every computer</span>
        <input type="password" bind:value={passphrase} minlength="12" autocomplete="new-password" required /></label>
      <label>Passphrase again <input type="password" bind:value={again} autocomplete="new-password" required /></label>
      <p class="note">Nobody can recover the passphrase. On the next computer enter the same place and passphrase: the hosts of both are put together.</p>
      {#if error}<p class="err">{error}</p>{/if}
      <div class="actions">
        <span class="spacer"></span>
        <button type="button" class="ghost" onclick={onclose}>Cancel</button>
        <button type="submit" class="primary" disabled={working}>{working ? "Checking…" : "Start syncing"}</button>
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
  p { margin: 0; overflow-wrap: anywhere; }
  form { display: flex; flex-direction: column; gap: 12px; }
  label { display: flex; flex-direction: column; gap: 5px; font-size: 12px; color: var(--muted); }
  .hint { color: var(--faint); font-size: 11px; }
  .note { font-size: 12px; color: var(--faint); line-height: 1.5; }
  .err { color: #eb5757; font-size: 12px; }
  .actions { display: flex; gap: 8px; padding-top: 10px; }
  .spacer { flex: 1; }
</style>
