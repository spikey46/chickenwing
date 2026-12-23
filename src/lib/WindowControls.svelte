<!-- ChickenWing - window controls for the integrated title bar.
     SPDX-License-Identifier: GPL-3.0-or-later -->
<script lang="ts">
  import { onMount } from "svelte";
  import { getCurrentWindow } from "@tauri-apps/api/window";
  import Icon from "./Icon.svelte";

  const win = getCurrentWindow();
  let maximized = $state(false);
  const maximizeLabel = $derived(maximized ? "Restore window" : "Maximize window");

  async function syncMaximized() {
    maximized = await win.isMaximized();
  }
  onMount(syncMaximized);
</script>

<svelte:window onresize={syncMaximized} />

<div class="controls">
  <button title="Minimize window" aria-label="Minimize window" onclick={() => win.minimize()}>
    <Icon name="minimize" />
  </button>
  <button title={maximizeLabel} aria-label={maximizeLabel} onclick={() => win.toggleMaximize()}>
    <Icon name={maximized ? "restore" : "maximize"} />
  </button>
  <button class="close" title="Close window" aria-label="Close window" onclick={() => win.close()}>
    <Icon name="close" />
  </button>
</div>

<style>
  .controls { display: flex; flex: none; align-items: center; gap: 2px; padding: 0 8px; }
  .controls::before { content: ""; height: 20px; width: 1px; background: var(--line); margin-right: 8px; }
  button { display: grid; place-items: center; padding: 0; width: 32px; height: 32px; border: 0; border-radius: 7px;
    background: transparent; color: var(--muted); }
  button:hover { color: var(--text); background: var(--hover2); }
  button.close:hover { color: white; background: #c83d42; }
</style>
