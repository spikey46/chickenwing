<!-- ChickenWing - About: version, links, and what changed in each release (CHANGELOG.md).
     SPDX-License-Identifier: GPL-3.0-or-later -->
<script lang="ts">
  import { getVersion } from "@tauri-apps/api/app";
  import { openUrl } from "@tauri-apps/plugin-opener";
  import changelog from "../../CHANGELOG.md?raw";

  let { onclose }: { onclose: () => void } = $props();

  const REPO = "https://github.com/spikey46/chickenwing";
  let version = $state("");
  getVersion().then((v) => (version = v)).catch(() => {});

  // "## 0.4.6 - 2026-12-25" starts a release, "- text" is one change of it
  const releases = (() => {
    const out: { version: string; date: string; changes: string[] }[] = [];
    for (const line of changelog.split(/\r?\n/)) {
      const head = line.match(/^## +(\S+)(?: +- +(.+))?$/);
      if (head) out.push({ version: head[1], date: head[2] ?? "", changes: [] });
      else if (line.startsWith("- ") && out.length) out[out.length - 1].changes.push(line.slice(2).replaceAll("`", ""));
    }
    return out;
  })();

  const open = (url: string) => (e: Event) => { e.preventDefault(); openUrl(url).catch(() => {}); };
</script>

<svelte:window onkeydown={(e) => { if (e.key === "Escape") onclose(); }} />
<div class="backdrop" role="presentation" onclick={onclose}></div>
<div class="sheet" role="dialog" aria-label="About ChickenWing">
  <div class="head">
    <img src="/logo.svg" alt="" width="56" height="56" />
    <div>
      <h2>ChickenWing</h2>
      <div class="version">{version ? `Version ${version}` : "\u00a0"}</div>
    </div>
  </div>
  <p class="note">A friendly SSH host manager on top of your system OpenSSH. Free software under the
    <a href="https://www.gnu.org/licenses/gpl-3.0.html" onclick={open("https://www.gnu.org/licenses/gpl-3.0.html")}>GPL-3.0</a>.</p>
  <div class="links">
    <a href={REPO} onclick={open(REPO)}>Source code</a>
    <a href={`${REPO}/issues`} onclick={open(`${REPO}/issues`)}>Report a problem</a>
    <a href={`${REPO}/releases`} onclick={open(`${REPO}/releases`)}>All downloads</a>
  </div>

  <h3>What's new</h3>
  <div class="log">
    {#each releases as r (r.version)}
      <section class={{ current: r.version === version }}>
        <h4>{r.version}{#if r.version === version}<span class="tag">this version</span>{/if}<span class="date">{r.date}</span></h4>
        <ul>{#each r.changes as c}<li>{c}</li>{/each}</ul>
      </section>
    {/each}
  </div>
  <div class="actions">
    <span class="spacer"></span>
    <!-- svelte-ignore a11y_autofocus -->
    <button class="ghost" onclick={onclose} autofocus>Close</button>
  </div>
</div>

<style>
  .backdrop { position: fixed; inset: 0; background: #0009; z-index: 10; }
  .sheet {
    position: fixed; z-index: 11; top: 0; right: 0; bottom: 0; width: min(460px, 100vw);
    background: var(--panel); border-left: 1px solid var(--line); padding: 22px 24px;
    display: flex; flex-direction: column; gap: 12px; box-shadow: -20px 0 40px var(--shadow);
  }
  .head { display: flex; align-items: center; gap: 14px; }
  h2 { margin: 0; font-size: 18px; }
  .version { font-size: 12px; color: var(--muted); font-family: monospace; margin-top: 2px; }
  .note { font-size: 12px; color: var(--muted); margin: 0; line-height: 1.5; }
  .links { display: flex; flex-wrap: wrap; gap: 6px 16px; font-size: 12px; }
  a { color: var(--accent); }
  h3 { margin: 8px 0 0; font-size: 13px; }
  .log { flex: 1; min-height: 0; overflow-y: auto; display: flex; flex-direction: column; gap: 10px; padding-right: 4px; }
  section { background: var(--bg); border: 1px solid var(--line); border-radius: 8px; padding: 10px 12px; }
  section.current { border-color: var(--accent); }
  h4 { margin: 0 0 6px; font-size: 13px; display: flex; align-items: baseline; gap: 8px; }
  .tag { font-size: 10px; font-weight: 400; color: var(--accent); }
  .date { margin-left: auto; font-size: 11px; font-weight: 400; color: var(--faint); }
  ul { margin: 0; padding-left: 18px; font-size: 12px; color: var(--muted); line-height: 1.5; }
  .actions { display: flex; gap: 8px; padding-top: 4px; }
  .spacer { flex: 1; }
</style>
