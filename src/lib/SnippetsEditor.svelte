<!-- ChickenWing - snippets: commands kept to type into a terminal.
     SPDX-License-Identifier: GPL-3.0-or-later -->
<script lang="ts">
  import type { Snippet } from "./api";

  let { snippets, onsave, onclose }: {
    snippets: Snippet[];
    onsave: (s: Snippet[]) => void;
    onclose: () => void;
  } = $props();

  let edit = $state<Snippet | null>(null);
  const known = $derived(snippets.some((s) => s.id === edit?.id));

  function save(e: Event) {
    e.preventDefault();
    if (!edit || !edit.text.trim()) return;
    const text = edit.text.replace(/\s+$/, "");
    const s: Snippet = { ...edit, text, name: edit.name.trim() || text.split("\n")[0].slice(0, 60) };
    onsave(known ? snippets.map((x) => (x.id === s.id ? s : x)) : [...snippets, s]);
    edit = null;
  }
  function remove() {
    onsave(snippets.filter((s) => s.id !== edit?.id));
    edit = null;
  }
</script>

<svelte:window onkeydown={(e) => { if (e.key === "Escape") { if (edit) edit = null; else onclose(); } }} />
<div class="backdrop" role="presentation" onclick={onclose}></div>
<div class="sheet" role="dialog" aria-label="Snippets">
  <h2>Snippets</h2>
  <p class="note">Commands you type often. In a terminal press <b>Ctrl+Shift+P</b> and pick one; with Cluck to all on,
    it goes to every pane. They are kept as plain text: do not put passwords in them.</p>
  {#if !edit}
    <div class="list">
      {#each snippets as s (s.id)}
        <button class="row" disabled={s.remote} title={s.remote ? `Shared by the server, change it there: ${s.text}` : "Edit"} onclick={() => (edit = { ...s })}>
          <span class="name">{s.name}</span>
          <span class="meta">{s.text}</span>
          <span class="uses">{s.remote ? "shared" : s.run ? "runs" : "types"}</span>
        </button>
      {:else}
        <p class="note">No snippets yet.</p>
      {/each}
    </div>
    <div class="actions">
      <button class="primary" onclick={() => (edit = { id: crypto.randomUUID(), name: "", text: "", run: false })}>＋ New snippet</button>
      <span class="spacer"></span>
      <button class="ghost" onclick={onclose}>Close</button>
    </div>
  {:else}
    <form onsubmit={save}>
      <label>Name <input bind:value={edit.name} placeholder="defaults to the command" /></label>
      <label>Command
        <!-- svelte-ignore a11y_autofocus -->
        <textarea bind:value={edit.text} rows="6" required autofocus spellcheck="false" placeholder="journalctl -fu nginx"></textarea>
      </label>
      <label class="check"><input type="checkbox" bind:checked={edit.run} /> Run it at once (press Enter after it)</label>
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
    position: fixed; z-index: 11; top: 0; right: 0; bottom: 0; width: min(460px, 100vw);
    background: var(--panel); border-left: 1px solid var(--line); padding: 22px 24px;
    display: flex; flex-direction: column; gap: 12px; overflow-y: auto; box-shadow: -20px 0 40px var(--shadow);
  }
  h2 { margin: 0; font-size: 18px; }
  form { display: flex; flex-direction: column; gap: 12px; flex: 1; }
  label { display: flex; flex-direction: column; gap: 5px; font-size: 12px; color: var(--muted); }
  .check { flex-direction: row; align-items: center; gap: 8px; }
  textarea { font-family: "JetBrains Mono", monospace; font-size: 12px; }
  .note { font-size: 12px; color: var(--faint); margin: 0; line-height: 1.5; }
  .list { display: flex; flex-direction: column; gap: 6px; }
  .row { display: grid; grid-template-columns: minmax(0, 1fr) auto; gap: 2px 10px; text-align: left; background: var(--bg);
    border: 1px solid var(--line); border-radius: 8px; padding: 9px 12px; color: var(--text); }
  .row:disabled { opacity: 1; cursor: default; }
  .row:hover:enabled { border-color: var(--accent); }
  .name { font-weight: 600; }
  .meta { grid-column: 1; font-size: 11px; color: var(--muted); font-family: monospace; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  .uses { grid-row: 1 / span 2; grid-column: 2; align-self: center; font-size: 11px; color: var(--faint); }
  .actions { display: flex; gap: 8px; margin-top: auto; padding-top: 10px; }
  .spacer { flex: 1; }
</style>
