<!-- ChickenWing - a question of a background ssh or git: password, passphrase, unknown host key.
     SPDX-License-Identifier: GPL-3.0-or-later -->
<script lang="ts">
  import type { Ask } from "./api";
  import { focusNow } from "./focus";

  let { ask, onanswer }: { ask: Ask; onanswer: (answer: string | null) => void } = $props();

  let text = $state("");
  const yesNo = $derived(ask.hint === "confirm" || /\(yes\/no/i.test(ask.prompt));
  // a user name may be read by anyone; everything else ssh asks for is a secret
  const plain = $derived(/^username/i.test(ask.prompt));
</script>

<svelte:window onkeydown={(e) => { if (e.key === "Escape") { e.stopPropagation(); onanswer(null); } }} />
<div class="bg" role="dialog" aria-label={ask.title}>
  <form class="box" onsubmit={(e) => { e.preventDefault(); onanswer(yesNo ? "yes" : text); }}>
    <h4>{ask.title}</h4>
    <p>{ask.prompt}</p>
    {#if !yesNo}
      <input type={plain ? "text" : "password"} bind:value={text} {@attach focusNow} autocomplete="off" aria-label={ask.prompt} />
    {/if}
    <div class="actions">
      <button type="button" class="ghost" {@attach yesNo ? focusNow : undefined} onclick={() => onanswer(null)}>{yesNo ? "No" : "Cancel"}</button>
      <button type="submit" class="primary">{yesNo ? "Yes" : "OK"}</button>
    </div>
  </form>
</div>

<style>
  .bg { position: fixed; inset: 0; background: #0009; z-index: 70; display: flex; justify-content: center; align-items: flex-start; padding-top: 14vh; }
  .box { width: min(460px, 90vw); background: var(--panel2); border: 1px solid var(--line); border-radius: 10px; padding: 16px;
    box-shadow: 0 20px 50px var(--shadow); display: flex; flex-direction: column; gap: 12px; }
  h4 { margin: 0; font-size: 14px; }
  p { margin: 0; font-size: 13px; line-height: 1.5; color: var(--muted); white-space: pre-wrap; overflow-wrap: anywhere; }
  .actions { display: flex; justify-content: flex-end; gap: 8px; }
</style>
