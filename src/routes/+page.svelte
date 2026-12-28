<!-- ChickenWing - main window: host dashboard + terminal tabs.
     SPDX-License-Identifier: GPL-3.0-or-later -->
<script lang="ts">
  import { onMount } from "svelte";
  import { SvelteSet } from "svelte/reactivity";
  import { isTauri } from "@tauri-apps/api/core";
  import { getCurrentWindow } from "@tauri-apps/api/window";
  import { homeDir, join } from "@tauri-apps/api/path";
  import { open as openDialog, save as saveDialog } from "@tauri-apps/plugin-dialog";
  import { openUrl } from "@tauri-apps/plugin-opener";
  import { listen } from "@tauri-apps/api/event";
  import { checkUpdate, type Update } from "$lib/update";
  import { api, newHost, newGroup, effective, target, groupPath, groupTree, subtree, vpnOf, type Ask, type Candidate, type Forward, type ForwardStatus, type Group, type Host, type Login, type Snippet, type Store, type VpnStatus } from "$lib/api";
  import Terminal from "$lib/Terminal.svelte";
  import HostEditor from "$lib/HostEditor.svelte";
  import GroupEditor from "$lib/GroupEditor.svelte";
  import LoginsEditor from "$lib/LoginsEditor.svelte";
  import ImportPreview from "$lib/ImportPreview.svelte";
  import ServerDialog from "$lib/ServerDialog.svelte";
  import About from "$lib/About.svelte";
  import VpnEditor from "$lib/VpnEditor.svelte";
  import Files from "$lib/Files.svelte";
  import SnippetsEditor from "$lib/SnippetsEditor.svelte";
  import ForwardsEditor from "$lib/ForwardsEditor.svelte";
  import SyncDialog from "$lib/SyncDialog.svelte";
  import AskDialog from "$lib/AskDialog.svelte";
  import { writers } from "$lib/writers";
  import { focusNow } from "$lib/focus";
  import Icon from "$lib/Icon.svelte";
  import WindowControls from "$lib/WindowControls.svelte";
  import { theme, applyTheme, toggleTheme } from "$lib/theme.svelte";
  import { grid, leaf, split, graft, remove, setRatio, measure, type Node, type Dir } from "$lib/layout";

  // a tab holds one or more panes; a tab with several panes is a "Coop"
  type Pane = { id: string; host: Host | null; ended: boolean; files: boolean }; // files = SFTP instead of a terminal
  type Tab = { id: string; title: string; color: string; panes: Pane[]; focus: string; renamed: boolean;
               layout: Node; groupId: string | null; broadcast: boolean };
  // tab groups: several tabs opened together, shown under one coloured chip
  type TabGroup = { id: string; name: string; color: string; collapsed: boolean };
  let tabGroups = $state<TabGroup[]>([]);
  let tgctx = $state<{ x: number; y: number; gid: string } | null>(null);

  let store = $state<Store>({ version: 2, groups: [], hosts: [], logins: [], vpns: [], snippets: [], forwards: [] });
  let tabs = $state<Tab[]>([]);
  let activeTab = $state<string>("hosts");
  let customTitlebar = $state(false);
  // left bar: pinned stays beside every tab, unpinned slides over the content and closes again
  let pinned = $state(localStorage.getItem("sidebar") !== "unpinned");
  let peek = $state(false); // open while unpinned
  $effect(() => localStorage.setItem("sidebar", pinned ? "pinned" : "unpinned"));
  const refocusTerm = () => requestAnimationFrame(() => {
    if (activeTab !== "hosts") document.querySelector<HTMLElement>(".pane.focused:not(.hidden) textarea, .pane.single:not(.hidden) textarea")?.focus();
  });
  function toggleSide() {
    if (pinned) { pinned = false; peek = false; refocusTerm(); }
    else if (peek) closePeek();
    else { (document.activeElement as HTMLElement | null)?.blur(); peek = true; } // keys must not reach the terminal underneath
  }
  function closePeek() { if (!peek) return; peek = false; refocusTerm(); }
  function togglePin() { pinned = !pinned; peek = !pinned; if (pinned) refocusTerm(); }
  function showGroup(id: string | null) { selectedGroup = id; activeTab = "hosts"; peek = false; }
  // "Show hosts": groups in the left bar unfold into their hosts, to connect without leaving the terminal
  let sideHosts = $state(localStorage.getItem("sidebar-hosts") === "1");
  $effect(() => localStorage.setItem("sidebar-hosts", sideHosts ? "1" : "0"));
  const opened = new SvelteSet<string>(); // groups unfolded to their hosts
  let sideQuery = $state("");
  let hctx = $state<{ x: number; y: number; h: Host } | null>(null);
  const byLabel = (a: Host, b: Host) => a.label.localeCompare(b.label, undefined, { numeric: true });
  const hostsIn = $derived.by(() => {
    const m = new Map<string, Host[]>();
    for (const h of store.hosts) {
      const k = keyOf(h);
      if (!m.has(k)) m.set(k, []);
      m.get(k)!.push(h);
    }
    for (const list of m.values()) list.sort(byLabel);
    return m;
  });
  const sideFound = $derived.by(() => {
    const q = sideQuery.trim().toLowerCase();
    if (!q) return [];
    return store.hosts.filter((h) => [h.label, h.address, h.user, ...h.tags].some((x) => x.toLowerCase().includes(q))).sort(byLabel);
  });
  const flip = (set: SvelteSet<string>, id: string) => { if (set.has(id)) set.delete(id); else set.add(id); };
  function clickGroup(id: string) {
    if (!sideHosts) { showGroup(id); return; }
    flip(opened, id);
    if (opened.has(id)) folded.delete(id);
    if (activeTab === "hosts") selectedGroup = id;
  }
  // the arrow folds subgroups; on a group without them it unfolds its hosts
  const clickCaret = (id: string) => flip(hasKids.has(id) ? folded : opened, id);
  function connectSide(h: Host, beside = false) {
    hctx = null;
    peek = false;
    if (beside && activeTab !== "hosts") addPane(activeTab, h, "row");
    else connect(h);
  }
  function openSideCtx(h: Host, e: MouseEvent) {
    e.preventDefault(); e.stopPropagation();
    ctx = null; gctx = null; tctx = null; tgctx = null;
    hctx = { x: Math.min(e.clientX, innerWidth - 200), y: Math.min(e.clientY, innerHeight - 150), h };
  }
  let selectedGroup = $state<string | null>(null); // null = all, "__none__" = ungrouped
  let query = $state("");
  let editing = $state<Host | null>(null);
  let editingGroup = $state<Group | null>(null);
  let showLogins = $state(false);
  let toast = $state("");
  let saves = 0;
  let showServer = $state(false);
  let showAbout = $state(false);
  let showVpns = $state(false);
  let showSnippets = $state(false);
  let showForwards = $state<{ host: string | null } | null>(null);
  let showSync = $state(false);
  let confirming = $state<{ text: string; action: string; run: () => void } | null>(null);
  // questions of background connections (SFTP, port forwarding, sync), one at a time
  let asks = $state<Ask[]>([]);
  function answerAsk(answer: string | null) {
    const a = asks.shift();
    if (a) api.answerAsk(a.id, answer);
  }
  let forwardLive = $state<ForwardStatus[]>([]);
  async function startForward(f: Forward) {
    const h = store.hosts.find((x) => x.id === f.host);
    if (!h) return say("The host of this forwarding is gone");
    try { await api.forwardStart($state.snapshot(f), $state.snapshot(h) as Host, $state.snapshot(store.groups) as Group[], $state.snapshot(store.logins) as Login[]); }
    catch (e) { say(`${e}`); }
  }
  // imports open a preview table first; nothing is added until it is confirmed there
  let importing = $state<{ source: string; rows: Candidate[]; sharedGroup: boolean } | null>(null);
  /** Something is open on top of the window: its keys are not the dashboard's. */
  const overlay = $derived(!!(editing || editingGroup || showLogins || importing || showServer || showAbout || showVpns || showSnippets || showForwards || showSync || confirming || asks.length));

  const SHARED = "You may not change these shared entries: they are managed on the server";
  const PARTLY_SHARED = "Pick either your own hosts or shared ones";
  let syncing = $state(false);
  async function syncServer(quiet = false) {
    if (syncing) return;
    syncing = true;
    try {
      const r = await api.serverSync();
      store = r.store;
      if (!quiet) say(`Synced ${r.hosts} shared hosts${r.refused ? `, ${r.refused} unsafe entries refused` : ""}`);
    } catch (e) { say(`Sync failed: ${e}`); }
    finally { syncing = false; }
  }
  // a newer release on GitHub, checked once at start; being offline is not an error
  let update = $state<Update | null>(null);
  let updating = $state<number | null | false>(false); // false = idle, null = busy (size unknown), n = percent
  async function runUpdate() {
    const u = update;
    if (!u) return;
    if (!u.install) { openUrl(u.url).catch((e) => say(`${e}`)); return; }
    if (updating !== false) return;
    updating = null;
    try { await u.install((p) => (updating = p)); }
    catch (e) { updating = false; say(`Update failed: ${e} · opening the download page`); openUrl(u.url).catch(() => {}); }
  }
  let importMenu = $state(false);
  let searchEl: HTMLInputElement;
  // multi-select (click, Ctrl+click, Shift+click) + right-click menu
  const sel = new SvelteSet<string>();
  let anchor: string | null = null;
  let ctx = $state<{ x: number; y: number } | null>(null);
  let undo = $state<Store | null>(null); // store before the last delete
  let gctx = $state<{ x: number; y: number; gid: string } | null>(null);
  let tctx = $state<{ x: number; y: number; tid: string } | null>(null);
  let dialog = $state<{ kind: "add" | "rename" | "snippet"; tid: string; text: string } | null>(null);
  let moving = $state<string[] | null>(null); // host ids being moved to another group
  const dialogHosts = $derived.by(() => {
    if (dialog?.kind !== "add") return [];
    const q = dialog.text.trim().toLowerCase();
    return store.hosts.filter((h) => !q || [h.label, h.address, ...h.tags].some((x) => x.toLowerCase().includes(q))).slice(0, 40);
  });

  const dialogSnippets = $derived.by(() => {
    if (dialog?.kind !== "snippet") return [];
    const q = dialog.text.trim().toLowerCase();
    return store.snippets.filter((s) => !q || s.name.toLowerCase().includes(q) || s.text.toLowerCase().includes(q));
  });
  /** Types a snippet into the focused terminal, or into all of them with Cluck to all. */
  function sendSnippet(s: Snippet) {
    const t = tabs.find((x) => x.id === dialog?.tid);
    dialog = null;
    if (!t) return;
    const keys = s.text.replace(/\r?\n/g, "\r") + (s.run ? "\r" : "");
    const to = t.panes.filter((p) => !p.files && !p.ended && (t.broadcast || p.id === t.focus));
    if (!to.length) return say("This pane has no terminal to type into");
    for (const p of to) writers.get(p.id)?.(keys);
    refocusTerm();
  }
  function openSnippets(t: Tab | undefined) {
    if (!t) return;
    if (store.snippets.length) dialog = { kind: "snippet", tid: t.id, text: "" };
    else { (document.activeElement as HTMLElement | null)?.blur(); showSnippets = true; }
  }

  const groupById = $derived(new Map(store.groups.map((g) => [g.id, g])));
  // with a server connected the left bar has two sources: this computer and the server
  const keyOf = (h: Host) => h.group ?? (store.server && h.remote ? "__shared_none__" : "__none__");
  const isShared = (h: Host) => (h.group ? !!groupById.get(h.group)?.remote : !!h.remote);
  const NAMES: Record<string, string> = { __none__: "Ungrouped", __shared_none__: "Ungrouped on the server", __local__: "This computer", __server__: "Server" };
  const sources = $derived(store.server
    ? [
        { id: "__local__", name: "This computer", remote: false as boolean | null, none: "__none__", count: store.hosts.filter((h) => !isShared(h)).length },
        { id: "__server__", name: `Server · ${store.server.url.replace(/^https?:\/\//, "")}`, remote: true as boolean | null, none: "__shared_none__", count: store.hosts.filter(isShared).length },
      ]
    : [{ id: "", name: "", remote: null as boolean | null, none: "__none__", count: store.hosts.length }]);
  $effect(() => { if (!store.server && ["__local__", "__server__", "__shared_none__"].includes(selectedGroup ?? "")) selectedGroup = null; });
  // looking at the server's hosts, a new host goes to the server
  const serverView = $derived(!!store.server && (selectedGroup === "__server__" || selectedGroup === "__shared_none__" || !!groupById.get(selectedGroup ?? "")?.remote));
  const viewName = $derived(selectedGroup === null ? "All hosts" : NAMES[selectedGroup] ?? groupPath(selectedGroup, store.groups));
  const firstRun = $derived(!store.hosts.length && selectedGroup === null && !query.trim());
  let newToServer = $state(false);
  let adding = false;
  function addHost() {
    const picked = selectedGroup && !(selectedGroup in NAMES) ? selectedGroup : null;
    newToServer = serverView;
    const target = serverView
      ? (store.groups.find((g) => g.id === picked && g.editable) ?? store.groups.find((g) => g.remote && g.editable))?.id ?? "__new__"
      : picked;
    editing = newHost(target);
  }
  const counts = $derived.by(() => {
    const c = new Map<string, number>();
    for (const h of store.hosts) c.set(keyOf(h), (c.get(keyOf(h)) ?? 0) + 1);
    // a group also counts the hosts of its subgroups
    const total = new Map<string, number>([["__none__", c.get("__none__") ?? 0], ["__shared_none__", c.get("__shared_none__") ?? 0]]);
    for (const g of store.groups) {
      let n = 0;
      for (const id of subtree(g.id, store.groups)) n += c.get(id) ?? 0;
      total.set(g.id, n);
    }
    return total;
  });
  const gn = $derived(gctx ? counts.get(gctx.gid) ?? 0 : 0);
  const tree = $derived(groupTree(store.groups));
  const hasKids = $derived(new Set(store.groups.map((g) => g.parent).filter(Boolean) as string[]));
  const folded = new SvelteSet<string>(); // collapsed in the sidebar
  const hiddenInTree = (g: Group) => {
    let p = g.parent;
    while (p) { if (folded.has(p)) return true; p = groupById.get(p)?.parent ?? null; }
    return false;
  };
  const visible = $derived.by(() => {
    const q = query.trim().toLowerCase();
    const inSel = selectedGroup && !(selectedGroup in NAMES) ? subtree(selectedGroup, store.groups) : null;
    const inView = (h: Host) =>
      selectedGroup === null ? true
      : inSel ? inSel.has(h.group ?? "")
      : selectedGroup === "__local__" ? !isShared(h)
      : selectedGroup === "__server__" ? isShared(h)
      : keyOf(h) === selectedGroup;
    return store.hosts
      .filter(inView)
      .filter((h) =>
        !q ||
        [h.label, h.address, h.user, ...h.tags, groupPath(h.group, store.groups)]
          .some((s) => s.toLowerCase().includes(q)),
      );
  });
  // when searching or showing all: sections per group
  const sections = $derived.by(() => {
    const m = new Map<string, Host[]>();
    for (const h of visible) {
      const k = h.group ?? "__none__";
      if (!m.has(k)) m.set(k, []);
      m.get(k)!.push(h);
    }
    const order = [...tree.map((x) => x.g.id), "__none__"];
    return order.filter((k) => m.has(k)).map((k) => ({
      id: k,
      name: k === "__none__" ? "Ungrouped" : groupPath(k, store.groups),
      color: k === "__none__" ? "#6b7280" : groupById.get(k)?.color ?? "#6b7280",
      hosts: m.get(k)!.sort((a, b) => a.label.localeCompare(b.label, undefined, { numeric: true })),
    }));
  });

  // hosts with a live terminal tab
  const connectedIds = $derived(new Set(tabs.flatMap((t) => t.panes).filter((p) => !p.ended && !p.files && p.host).map((p) => p.host!.id)));
  const flat = $derived(sections.flatMap((s) => s.hosts));
  const picked = $derived(flat.filter((h) => sel.has(h.id)));
  const pickedShared = $derived(picked.some((h) => h.remote)); // the server owns these
  const pickedLocked = $derived(picked.some((h) => h.remote && !h.editable));

  function clickCard(h: Host, e: MouseEvent) {
    ctx = null;
    if (e.ctrlKey || e.metaKey) {
      if (sel.has(h.id)) sel.delete(h.id); else sel.add(h.id);
      anchor = h.id;
    } else if (e.shiftKey && anchor) {
      const a = flat.findIndex((x) => x.id === anchor), b = flat.findIndex((x) => x.id === h.id);
      if (a < 0 || b < 0) { sel.clear(); sel.add(h.id); anchor = h.id; return; }
      sel.clear();
      for (const x of flat.slice(Math.min(a, b), Math.max(a, b) + 1)) sel.add(x.id);
    } else {
      sel.clear(); sel.add(h.id); anchor = h.id;
    }
  }
  // rubber band: drag over the empty space of the dashboard to pick every card the box touches
  let contentEl = $state<HTMLElement>();
  let band = $state<{ x: number; y: number; w: number; h: number } | null>(null);
  let banded = false; // the click that ends a drag must not clear the selection
  function startBand(e: PointerEvent) {
    const el = contentEl;
    if (!el || e.button !== 0 || (e.target as HTMLElement).closest(".card, .toolbar, button, a, input")) return;
    if (e.clientX >= el.getBoundingClientRect().left + el.clientWidth) return; // the scrollbar
    // the start is kept in scrolled coordinates, so the box grows while the list scrolls under it
    const sx = e.clientX, sy = e.clientY + el.scrollTop;
    const base = e.ctrlKey || e.metaKey || e.shiftKey ? new Set(sel) : new Set<string>();
    let last = e;
    const update = () => {
      const cy = last.clientY + el.scrollTop;
      if (!band && Math.abs(last.clientX - sx) < 5 && Math.abs(cy - sy) < 5) return;
      if (!band) { ctx = null; window.getSelection()?.removeAllRanges(); }
      const box = { x: Math.min(sx, last.clientX), y: Math.min(sy, cy) - el.scrollTop, w: Math.abs(last.clientX - sx), h: Math.abs(cy - sy) };
      band = box;
      sel.clear();
      for (const id of base) sel.add(id);
      for (const c of el.querySelectorAll<HTMLElement>(".card[data-id]")) {
        const r = c.getBoundingClientRect();
        if (r.left < box.x + box.w && r.right > box.x && r.top < box.y + box.h && r.bottom > box.y) sel.add(c.dataset.id!);
      }
    };
    const move = (ev: PointerEvent) => {
      last = ev;
      const r = el.getBoundingClientRect(); // scroll when the pointer leaves the list
      if (ev.clientY < r.top + 24) el.scrollTop -= 18; else if (ev.clientY > r.bottom - 24) el.scrollTop += 18;
      update();
    };
    const end = () => {
      window.removeEventListener("pointermove", move);
      window.removeEventListener("pointerup", end);
      window.removeEventListener("pointercancel", end);
      el.removeEventListener("scroll", update);
      if (band) { band = null; banded = true; setTimeout(() => (banded = false)); }
    };
    window.addEventListener("pointermove", move);
    window.addEventListener("pointerup", end);
    window.addEventListener("pointercancel", end);
    el.addEventListener("scroll", update);
  }
  function openCtx(h: Host, e: MouseEvent) {
    e.preventDefault();
    if (!sel.has(h.id)) { sel.clear(); sel.add(h.id); anchor = h.id; }
    ctx = { x: Math.min(e.clientX, window.innerWidth - 200), y: Math.max(0, Math.min(e.clientY, window.innerHeight - 260)) };
  }
  function connectPicked() { ctx = null; for (const h of picked) connect(h); }
  function movePicked() {
    ctx = null;
    if (picked.some((h) => h.remote)) return say(SHARED);
    if (picked.length) moving = picked.map((h) => h.id); }
  function moveTo(gid: string | null) {
    if (!moving) return;
    const ids = new Set(moving);
    const before = $state.snapshot(store) as Store;
    for (const h of store.hosts) if (ids.has(h.id)) h.group = gid;
    moving = null;
    persist();
    undo = before;
    say(`Moved ${ids.size} host${ids.size > 1 ? "s" : ""} to ${gid ? groupPath(gid, store.groups) : "Ungrouped"}`);
  }
  function coopPicked() { ctx = null; if (picked.length) openTab(picked); }
  function tabGroupPicked() {
    ctx = null;
    if (!picked.length) return;
    const gids = new Set(picked.map((h) => h.group ?? ""));
    const g0 = gids.size === 1 ? groupById.get([...gids][0]) : undefined;
    const tg: TabGroup = { id: crypto.randomUUID(), name: g0 ? g0.name : `${picked.length} hosts`, color: g0?.color ?? "#f2994a", collapsed: false };
    tabGroups.push(tg);
    const first = tabs.length;
    for (const h of picked) openTab([h], tg.id);
    activeTab = tabs[first].id;
  }
  function editPicked() { ctx = null; if (picked.length === 1) editing = picked[0]; }
  function duplicatePicked() {
    ctx = null;
    const copies: Host[] = [];
    for (const h of picked) {
      const c = { ...($state.snapshot(h) as Host), remote: false, id: crypto.randomUUID(), label: `${h.label} (copy)` };
      if (h.remote) { // a copy of a shared host leaves the shared group, so take what it inherited along
        const e = effective(h, store.groups);
        Object.assign(c, { user: e.user, port: e.port, jump: e.jump, group: null });
      }
      store.hosts.splice(store.hosts.findIndex((x) => x.id === h.id) + 1, 0, c);
      copies.push(c);
    }
    sel.clear(); for (const c of copies) sel.add(c.id);
    persist();
    say(copies.length === 1 ? `Duplicated ${copies[0].label}` : `Duplicated ${copies.length} hosts`);
  }
  function deletePicked() {
    ctx = null;
    if (!picked.length) return;
    if (pickedLocked) return say(SHARED);
    if (pickedShared) return picked.every((h) => h.remote) ? deleteShared([...picked]) : say(PARTLY_SHARED);
    const ids = new Set(picked.map((h) => h.id));
    const before = $state.snapshot(store) as Store;
    const n = ids.size, first = picked[0].label;
    store.hosts = store.hosts.filter((h) => !ids.has(h.id));
    sel.clear();
    persist();
    undo = before;
    say(n === 1 ? `Deleted ${first}` : `Deleted ${n} hosts`);
  }
  /** Shared hosts go away for everyone, so this one asks first. */
  function deleteShared(hosts: Host[]) {
    const what = hosts.length === 1 ? hosts[0].label : `${hosts.length} hosts`;
    confirming = { text: `Delete ${what} on the server? It disappears for everyone it is shared with, and this cannot be undone.`, action: "Delete", run: async () => {
      editing = null;
      try { for (const h of hosts) store = (await api.serverDeleteHost(h.id)).store; say(`Deleted ${what} on the server`); }
      catch (e) { say(`${e}`); }
      sel.clear();
    } };
  }
  function undoDelete() {
    if (!undo) return;
    store = undo;
    undo = null; toast = "";
    persist();
  }

  function openGroupCtx(gid: string, e: MouseEvent) {
    e.preventDefault();
    ctx = null;
    gctx = { x: Math.min(e.clientX, window.innerWidth - 260), y: Math.min(e.clientY, window.innerHeight - 120), gid };
  }
  function saveLogins(ls: Login[]) {
    const ids = new Set(ls.map((l) => l.id));
    // a deleted login is unpicked everywhere
    for (const g of store.groups) if (g.login && !ids.has(g.login)) g.login = null;
    for (const h of store.hosts) if (h.login && !ids.has(h.login)) h.login = null;
    store.logins = ls;
    persist();
  }
  // which VPNs are running: asked for only while there is a VPN at all
  let vpnLive = $state<VpnStatus[]>([]);
  const refreshVpns = () => api.wgStatus().then((s) => (vpnLive = s)).catch(() => {});
  $effect(() => {
    if (!store.vpns.length) { vpnLive = []; return; }
    refreshVpns();
    const t = setInterval(refreshVpns, 2000);
    return () => clearInterval(t);
  });
  const vpnOn = (id: string) => vpnLive.find((s) => s.id === id)?.connected ?? false;
  async function disconnectVpn(id: string) {
    await api.wgDisconnect(id).catch((e) => say(`${e}`));
    refreshVpns();
  }
  const vpnUsage = (id: string) =>
    store.groups.filter((g) => g.vpn === id).length + store.hosts.filter((h) => h.vpn === id).length;
  const vpnNote = (h: Host) => {
    const v = vpnOf(h, store.groups, store.vpns);
    return v && !v.off ? ` · VPN ${v.name}` : "";
  };
  /** Off = new sessions go directly; the ones already in the tunnel stay until they end. */
  function switchVpn(id: string, on: boolean) {
    const v = store.vpns.find((x) => x.id === id);
    if (!v) return;
    v.off = !on;
    persist();
    const running = vpnLive.find((s) => s.id === id);
    if (on || !running) return;
    if (running.sessions) say(`${v.name} is off for new sessions. ${running.sessions} open one${running.sessions === 1 ? " stays" : "s stay"} in it`);
    else disconnectVpn(id);
  }
  function renameVpn(id: string, name: string) {
    const v = store.vpns.find((x) => x.id === id);
    if (v) { v.name = name; persist(); }
  }
  const loginUsage = (id: string) =>
    store.groups.filter((g) => g.login === id).length + store.hosts.filter((h) => h.login === id).length;

  function editGroup() {
    if (!gctx) return;
    editingGroup = groupById.get(gctx.gid) ?? null;
    gctx = null;
  }
  function newSubgroup(parent: string | null) {
    gctx = null;
    editingGroup = newGroup("", parent ? groupById.get(parent)?.color ?? "#f2994a" : "#f2994a", parent);
  }
  function saveGroup(g: Group) {
    const i = store.groups.findIndex((x) => x.id === g.id);
    if (i >= 0) store.groups[i] = g; else store.groups.push(g);
    editingGroup = null;
    persist();
    say(`Saved group ${g.name}`);
  }

  function deleteGroup(withHosts: boolean) {
    if (!gctx) return;
    const gid = gctx.gid;
    gctx = null;
    const g = groupById.get(gid);
    if (g?.remote) return say(SHARED);
    const before = $state.snapshot(store) as Store;
    const all = subtree(gid, store.groups);
    const n = store.hosts.filter((h) => all.has(h.group ?? "")).length;
    if (withHosts) {
      // the group, its subgroups and all their hosts
      store.hosts = store.hosts.filter((h) => !all.has(h.group ?? ""));
      store.groups = store.groups.filter((x) => !all.has(x.id));
    } else {
      // hosts and subgroups move up one level
      for (const h of store.hosts) if (h.group === gid) h.group = g?.parent ?? null;
      for (const x of store.groups) if (x.parent === gid) x.parent = g?.parent ?? null;
      store.groups = store.groups.filter((x) => x.id !== gid);
    }
    if (selectedGroup && !store.groups.some((x) => x.id === selectedGroup)) selectedGroup = null;
    persist();
    undo = before;
    say(withHosts ? `Deleted ${g?.name} and ${n} hosts` : `Deleted group ${g?.name} (its hosts moved up)`);
  }

  function say(msg: string) {
    toast = msg;
    setTimeout(() => { if (toast === msg) { toast = ""; undo = null; } }, 6000);
  }

  // encrypted sync between your own computers (sync.rs): fetch, merge, push
  let cloudBusy = $state(false);
  let cloudAgain = false;
  let cloudError = $state("");
  let cloudTimer: ReturnType<typeof setTimeout> | undefined;
  let lastSync = $state(Number(localStorage.getItem("sync-last")) || 0);
  function cloudSoon() {
    if (!store.sync) return;
    clearTimeout(cloudTimer);
    cloudTimer = setTimeout(() => cloudSync(true), 5000);
  }
  async function cloudSync(quiet = false) {
    if (!store.sync) return;
    if (cloudBusy) { cloudAgain = true; return; }
    cloudBusy = true;
    let conflicts = 0, changed = false;
    try {
      for (let i = 0; ; i++) {
        await api.syncFetch(!quiet);
        for (;;) {
          const now = $state.snapshot(store) as Store;
          const r = await api.syncMerge(now);
          // edited in the meantime: merge once more, with the edit
          if (JSON.stringify($state.snapshot(store)) !== JSON.stringify(now)) continue;
          saves++; // an answer of an older save must not bring the old store back
          store = r.store;
          if (r.changed) undo = null; // it would take back the other computer's changes too
          changed ||= r.changed; conflicts += r.conflicts;
          const at = await api.syncPush(!quiet, r.push);
          if (at !== null) { lastSync = at; localStorage.setItem("sync-last", String(at)); }
          else if (i >= 4) throw "Another computer keeps changing the file: try again later";
          else break; // it was faster: fetch again
          cloudError = "";
          if (conflicts) say(`Synced. ${plural(conflicts, "entry", "entries")} changed on two computers: kept as on this one`);
          else if (!quiet) say(changed ? "Synced: changes from another computer added" : "Synced");
          return;
        }
      }
    } catch (e) {
      cloudError = `${e}`;
      if (!quiet) say(`Sync failed: ${e}`);
    } finally {
      cloudBusy = false;
      if (cloudAgain) { cloudAgain = false; cloudSoon(); }
    }
  }

  async function persist() {
    cloudSoon();
    const seq = ++saves;
    try {
      // the backend keeps shared entries as the server sent them: show what was really saved
      const saved = await api.save($state.snapshot(store) as Store);
      if (saved.server && seq === saves) store = saved;
    } catch (e) { say(`Save failed: ${e}`); }
  }

  const colorOf = (h: Host | null) => (h ? groupById.get(h.group ?? "")?.color ?? "#6b7280" : "#6b7280");
  const pane = (h: Host | null, files = false): Pane => ({ id: crypto.randomUUID(), host: h ? ($state.snapshot(h) as Host) : null, ended: false, files: files && !!h });
  function retitle(t: Tab) {
    if (t.renamed) return;
    t.title = t.panes.length === 1 ? `${t.panes[0].files ? "Files · " : ""}${t.panes[0].host?.label ?? "Local"}` : `Coop · ${t.panes.length}`;
    t.color = t.panes.length === 1 ? colorOf(t.panes[0].host) : "#f2994a";
  }
  function openTab(hosts: (Host | null)[], groupId: string | null = null, files: boolean[] = []) {
    const panes = hosts.map((h, i) => pane(h, files[i]));
    const t: Tab = { id: crypto.randomUUID(), title: "", color: "", panes, focus: panes[0].id, renamed: false,
                     layout: panes.length === 1 ? leaf(panes[0].id) : grid(panes.map((p) => p.id)), groupId, broadcast: false };
    retitle(t);
    tabs.push(t);
    activeTab = t.id;
  }
  function connect(h: Host | null) { openTab([h]); }
  function openFiles(h: Host) { openTab([h], null, [true]); }
  /** The files of the focused host, beside its terminal. */
  function filesBeside(t: Tab | undefined) {
    const h = t && focusedHost(t);
    if (t && h) addPane(t.id, h, "row", true);
    else if (t) say("A local terminal has no SFTP");
  }

  function closeTab(id: string) {
    const i = tabs.findIndex((t) => t.id === id);
    if (i < 0) return;
    tabs.splice(i, 1);
    if (activeTab === id) activeTab = tabs[i]?.id ?? tabs[i - 1]?.id ?? "hosts";
    tabGroups = tabGroups.filter((g) => tabs.some((t) => t.groupId === g.id));
  }
  function closePane(tid: string, pid: string) {
    const t = tabs.find((x) => x.id === tid);
    if (!t) return;
    if (t.panes.length <= 1) return closeTab(tid);
    const i = t.panes.findIndex((p) => p.id === pid);
    t.panes.splice(i, 1);
    t.layout = remove(t.layout, pid) ?? leaf(t.panes[0].id);
    if (t.focus === pid) t.focus = (t.panes[i] ?? t.panes[i - 1]).id;
    retitle(t);
  }
  /** New pane next to the focused one: dir "row" = split right, "col" = split down. */
  function addPane(tid: string, h: Host | null, dir: Dir = "row", files = false) {
    const t = tabs.find((x) => x.id === tid);
    if (!t) return;
    const p = pane(h, files);
    t.panes.push(p);
    t.layout = split(t.layout, t.focus, p.id, dir);
    t.focus = p.id;
    retitle(t);
    activeTab = tid;
  }
  /** Moves every pane of tab `sid` into tab `tid`, next to its focused pane; the sessions keep running. */
  function bringIn(tid: string, sid: string, dir: Dir = "row") {
    const t = tabs.find((x) => x.id === tid), s = tabs.find((x) => x.id === sid);
    if (!t || !s || t === s) return;
    t.panes.push(...s.panes);
    t.layout = graft(t.layout, t.focus, s.layout, dir);
    t.focus = s.focus;
    if (s.broadcast) t.broadcast = true;
    tabs.splice(tabs.indexOf(s), 1);
    tabGroups = tabGroups.filter((g) => tabs.some((x) => x.groupId === g.id));
    retitle(t);
    activeTab = tid;
  }
  /** Takes a pane out of its Coop into a tab of its own, still running. */
  function popOut(tid: string, pid: string) {
    const t = tabs.find((x) => x.id === tid);
    const p = t?.panes.find((x) => x.id === pid);
    if (!t || !p || t.panes.length < 2) return;
    const i = t.panes.indexOf(p);
    t.panes.splice(i, 1);
    t.layout = remove(t.layout, pid) ?? leaf(t.panes[0].id);
    if (t.focus === pid) t.focus = (t.panes[i] ?? t.panes[i - 1]).id;
    retitle(t);
    const n: Tab = { id: crypto.randomUUID(), title: "", color: "", panes: [p], focus: p.id, renamed: false,
                     layout: leaf(p.id), groupId: t.groupId, broadcast: false };
    retitle(n);
    tabs.splice(tabs.indexOf(t) + 1, 0, n);
    activeTab = n.id;
  }
  const focusedHost = (t: Tab) => t.panes.find((p) => p.id === t.focus)?.host ?? t.panes[0].host;

  // dragging a divider between panes
  function dragDivider(t: Tab, d: { node: string; dir: Dir; area: { x: number; y: number; w: number; h: number } }, e: PointerEvent) {
    e.preventDefault();
    const box = (e.currentTarget as HTMLElement).parentElement!.getBoundingClientRect();
    const el = e.currentTarget as HTMLElement;
    el.setPointerCapture(e.pointerId);
    const move = (ev: PointerEvent) => {
      const r = d.dir === "row"
        ? ((ev.clientX - box.left) / box.width - d.area.x) / d.area.w
        : ((ev.clientY - box.top) / box.height - d.area.y) / d.area.h;
      t.layout = setRatio(t.layout, d.node, r);
    };
    const up = () => { el.removeEventListener("pointermove", move); el.removeEventListener("pointerup", up); };
    el.addEventListener("pointermove", move);
    el.addEventListener("pointerup", up);
  }
  const pct = (v: number) => `${(v * 100).toFixed(4)}%`;
  const layouts = $derived(new Map(tabs.map((t) => [t.id, measure(t.layout)])));
  const full = { x: 0, y: 0, w: 1, h: 1 };
  const activeT = $derived(tabs.find((t) => t.id === activeTab) ?? null);
  // every pane of every tab, and which tab holds it (looked up live, so a moved pane follows its new tab)
  const paneList = $derived(tabs.flatMap((t) => t.panes));
  const tabOfPane = $derived(new Map(tabs.flatMap((t) => t.panes.map((p) => [p.id, t] as const))));
  const rectOf = (t: Tab, p: Pane) => layouts.get(t.id)?.panes.get(p.id) ?? full;

  // tab-group chip menu
  function openTabGroupCtx(gid: string, e: MouseEvent) {
    e.preventDefault();
    ctx = null; gctx = null; tctx = null;
    tgctx = { x: Math.min(e.clientX, window.innerWidth - 220), y: e.clientY, gid };
  }
  function tabGroupAction(a: "close" | "ungroup") {
    if (!tgctx) return;
    const gid = tgctx.gid;
    tgctx = null;
    if (a === "ungroup") for (const t of tabs) { if (t.groupId === gid) t.groupId = null; }
    else for (const t of tabs.filter((x) => x.groupId === gid)) closeTab(t.id);
    tabGroups = tabGroups.filter((g) => g.id !== gid);
  }

  // tab right-click menu
  function openTabCtx(tid: string, e: MouseEvent) {
    e.preventDefault();
    ctx = null; gctx = null;
    tctx = { x: Math.min(e.clientX, window.innerWidth - 230), y: Math.max(0, Math.min(e.clientY, window.innerHeight - 330)), tid };
  }
  const tctxTab = $derived(tctx ? tabs.find((t) => t.id === tctx!.tid) ?? null : null);
  function toggleBroadcast(t: Tab) {
    t.broadcast = !t.broadcast;
    say(t.broadcast ? `Cluck to all: typing goes to all ${t.panes.length} panes` : "Cluck to all off");
  }
  const tgOf = (t: Tab) => (t.groupId ? tabGroups.find((g) => g.id === t.groupId) : undefined);

  function tabAction(a: "dup" | "right" | "down" | "add" | "rename" | "others" | "close" | "broadcast" | "files" | "snippet", other?: string, dir: Dir = "row") {
    const t = tctxTab;
    tctx = null;
    if (!t) return;
    if (other) bringIn(t.id, other, dir);
    else if (a === "dup") openTab(t.panes.map((p) => p.host), t.groupId, t.panes.map((p) => p.files));
    else if (a === "files") filesBeside(t);
    else if (a === "snippet") openSnippets(t);
    else if (a === "right" || a === "down") addPane(t.id, focusedHost(t), a === "right" ? "row" : "col");
    else if (a === "add") dialog = { kind: "add", tid: t.id, text: "" };
    else if (a === "broadcast") toggleBroadcast(t);
    else if (a === "rename") dialog = { kind: "rename", tid: t.id, text: t.title };
    else if (a === "others") {
      tabs = tabs.filter((x) => x.id === t.id); activeTab = t.id;
      tabGroups = tabGroups.filter((g) => g.id === t.groupId);
    }
    else closeTab(t.id);
  }
  function dialogPick(h: Host) {
    if (!dialog) return;
    addPane(dialog.tid, h);
    dialog = null;
  }
  function dialogRename() {
    if (!dialog) return;
    const t = tabs.find((x) => x.id === dialog!.tid);
    const name = dialog.text.trim();
    if (t) { if (name) { t.title = name; t.renamed = true; } else { t.renamed = false; retitle(t); } }
    dialog = null;
  }

  async function saveHost(h: Host, newGroupName: string, shared = false) {
    if (shared) {
      if (adding) return; // a second Enter must not add it twice
      adding = true;
      try { store = (await api.serverAddHost(h, newGroupName)).store; editing = null; say("Added on the server"); }
      catch (e) { say(`${e}`); if (`${e}`.startsWith("Added")) editing = null; }
      finally { adding = false; }
      return;
    }
    const old = store.hosts.find((x) => x.id === h.id);
    if (h.remote && old && (["label", "address", "user", "port", "jump", "notes", "group"] as const).some((k) => h[k] !== old[k]) || (h.remote && old && h.tags.join() !== old.tags.join())) {
      if (adding) return;
      adding = true;
      try { store = (await api.serverUpdateHost(h)).store; editing = null; say("Saved on the server"); }
      catch (e) { say(`${e}`); if (`${e}`.startsWith("Saved")) editing = null; }
      finally { adding = false; }
      return;
    }
    if (newGroupName) {
      const palette = ["#f2994a", "#56ccf2", "#6fcf97", "#bb6bd9", "#eb5757", "#f2c94c", "#2f80ed"];
      const g = newGroup(newGroupName, palette[store.groups.length % palette.length]);
      store.groups.push(g);
      h.group = g.id;
    }
    const i = store.hosts.findIndex((x) => x.id === h.id);
    if (i >= 0) store.hosts[i] = h; else store.hosts.push(h);
    editing = null;
    persist();
  }

  function deleteHost(h: Host) {
    if (h.remote) return deleteShared([h]);
    store.hosts = store.hosts.filter((x) => x.id !== h.id);
    editing = null;
    persist();
  }

  const fileName = (p: string) => p.split(/[\\/]/).pop() ?? p;
  async function preview(kind: "ssh" | "csv", path: string | undefined, source: string) {
    importMenu = false;
    try { importing = { source, rows: await api.previewImport(kind, path), sharedGroup: kind === "ssh" }; }
    catch (e) { say(`Import failed: ${e}`); }
  }
  const importSsh = () => preview("ssh", undefined, "~/.ssh/config");
  // any OpenSSH config file (no extension, so no filter); its hosts connect with -F <file>
  async function importSshFile() {
    importMenu = false;
    const dir = await homeDir().then((h) => join(h, ".ssh")).catch(() => undefined);
    const path = await openDialog({ title: "Choose an SSH config file", defaultPath: dir });
    if (path) await preview("ssh", path as string, fileName(path as string));
  }
  async function importCsv() {
    importMenu = false;
    const path = await openDialog({ title: "Choose a CSV host list", filters: [{ name: "CSV", extensions: ["csv", "txt"] }] });
    if (path) await preview("csv", path as string, fileName(path as string));
  }
  async function applyImport(rows: Candidate[]) {
    const source = importing?.source ?? "";
    importing = null;
    try { const [s, n] = await api.applyImport(rows); store = s; say(`Imported ${n} ${n === 1 ? "host" : "hosts"} from ${source}`); }
    catch (e) { say(`Import failed: ${e}`); }
  }

  const plural = (n: number, w: string, many = `${w}s`) => `${n} ${n === 1 ? w : many}`;
  function exportSsh() {
    importMenu = false;
    confirming = { text: "Write your hosts to ~/.ssh/chickenwing.conf, and add one Include line for it at the top of ~/.ssh/config? The old config is kept as config.before-chickenwing. After that `ssh name` works in any terminal.", action: "Export", run: async () => {
      try {
        const r = await api.exportSshConfig();
        if (r.skipped.length) skippedExport = r; else say(`Exported ${plural(r.hosts, "host")} to ${r.path}`);
      } catch (e) { say(`Export failed: ${e}`); }
    } };
  }
  let skippedExport = $state<{ hosts: number; skipped: string[]; path: string } | null>(null);
  async function importBackup() {
    importMenu = false;
    const path = await openDialog({ filters: [{ name: "ChickenWing backup", extensions: ["json"] }] });
    if (!path) return;
    try {
      const [s, n, l] = await api.importBackup(path as string);
      store = s;
      say(`Imported ${plural(n, "host")} and ${plural(l, "login")}${l ? " (passwords are not in a backup: set them again in Saved logins)" : ""}`);
    } catch (e) { say(`Import failed: ${e}`); }
  }
  async function exportBackup() {
    importMenu = false;
    const path = await saveDialog({
      defaultPath: `chickenwing-${new Date().toISOString().slice(0, 10)}.json`,
      filters: [{ name: "ChickenWing backup", extensions: ["json"] }],
    });
    if (!path) return;
    try {
      const [n, l] = await api.exportBackup(path);
      say(`Exported ${plural(n, "host")} and ${plural(l, "login")} (without passwords)`);
    } catch (e) { say(`Export failed: ${e}`); }
  }

  function initials(s: string) {
    const p = s.replace(/[^a-zA-Z0-9 -]/g, "").split(/[\s-]+/).filter(Boolean);
    return ((p[0]?.[0] ?? "?") + (p[1]?.[0] ?? p[0]?.[1] ?? "")).toUpperCase();
  }

  function onKey(e: KeyboardEvent) {
    if (hctx && e.key === "Escape") { hctx = null; return; }
    if (peek && e.key === "Escape" && !ctx && !gctx) { e.preventDefault(); closePeek(); return; }
    const typing = (e.target as HTMLElement)?.closest?.("input, textarea, select, .xterm");
    if (activeTab === "hosts" && !typing && !overlay && !skippedExport) {
      if (e.key === "Escape") { sel.clear(); ctx = null; gctx = null; return; }
      if (e.ctrlKey && !e.shiftKey && e.key.toLowerCase() === "a") { e.preventDefault(); for (const h of flat) sel.add(h.id); return; }
      if (e.key === "Delete" && sel.size) { e.preventDefault(); deletePicked(); return; }
      if (e.key === "Enter" && sel.size && !(e.target as HTMLElement)?.closest?.(".card, button, a")) { e.preventDefault(); connectPicked(); return; }
    }
    if (asks.length || confirming) return;
    const mod = e.ctrlKey && e.shiftKey;
    if (mod && activeTab !== "hosts" && !overlay && !dialog && ["f", "p"].includes(e.key.toLowerCase())) {
      e.preventDefault();
      const t = tabs.find((x) => x.id === activeTab);
      if (e.key.toLowerCase() === "f") filesBeside(t); else openSnippets(t);
      return;
    }
    if (mod && e.key.toLowerCase() === "l") { e.preventDefault(); toggleSide(); return; }
    if (mod && e.key.toLowerCase() === "k") { e.preventDefault(); activeTab = "hosts"; setTimeout(() => searchEl?.focus()); }
    else if (mod && e.key.toLowerCase() === "t") { e.preventDefault(); connect(null); }
    else if (mod && e.key.toLowerCase() === "w" && activeTab !== "hosts") {
      e.preventDefault();
      const t = tabs.find((x) => x.id === activeTab);
      if (t) closePane(t.id, t.focus);
    }
    else if (mod && ["d", "s"].includes(e.key.toLowerCase()) && activeTab !== "hosts") {
      e.preventDefault();
      const t = tabs.find((x) => x.id === activeTab);
      if (t) addPane(t.id, focusedHost(t), e.key.toLowerCase() === "d" ? "row" : "col");
    }
    else if (mod && e.key.toLowerCase() === "b" && activeTab !== "hosts") {
      e.preventDefault();
      const t = tabs.find((x) => x.id === activeTab);
      if (t && t.panes.length > 1) toggleBroadcast(t);
    }
    else if (e.ctrlKey && e.key === "Tab") {
      e.preventDefault();
      const ids = ["hosts", ...tabs.map((t) => t.id)];
      const i = ids.indexOf(activeTab);
      activeTab = ids[(i + (e.shiftKey ? -1 : 1) + ids.length) % ids.length];
    }
  }

  function revealTab(el: HTMLElement) {
    // Reveal the active tab on selection and when the window gets narrower.
    const observer = new ResizeObserver(() => el.scrollIntoView({ block: "nearest", inline: "nearest" }));
    observer.observe(el.parentElement!);
    return () => observer.disconnect();
  }

  onMount(async () => {
    applyTheme();
    if (isTauri()) {
      getCurrentWindow().isDecorated().then((decorated) => (customTitlebar = !decorated))
        .catch((e) => say(`Could not detect window decorations: ${e}`));
    }
    try { store = await api.load(); } catch (e) { say(`${e}`); }
    if (isTauri()) {
      listen<Ask>("ask", (e) => { asks.push(e.payload); });
      listen<string>("ask-done", (e) => { asks = asks.filter((a) => a.id !== e.payload); });
      listen<Ask>("ask-note", (e) => say(`${e.payload.title}: ${e.payload.prompt}`));
      listen<ForwardStatus[]>("forwards", (e) => {
        const failed = e.payload.find((s) => s.state === "failed" && forwardLive.find((x) => x.id === s.id)?.state !== "failed");
        forwardLive = e.payload;
        if (failed && !showForwards) say(`Port forwarding ended: ${failed.error.split("\n").pop()}`);
      });
      api.forwardStatus().then((s) => (forwardLive = s)).catch(() => {});
      if (store.server) await syncServer(true); // offline: the hosts synced last stay
      cloudSync(true);
      setInterval(() => cloudSync(true), 600_000);
    }
    if (isTauri()) checkUpdate().then((u) => (update = u)).catch(() => {});
  });
</script>

<svelte:window onkeydown={onKey} onclick={(e) => { hctx = null; ctx = null; gctx = null; tctx = null; tgctx = null; if (!(e.target instanceof Element && e.target.closest(".menu-wrap"))) importMenu = false; }} onblur={() => { hctx = null; ctx = null; gctx = null; tctx = null; tgctx = null; importMenu = false; }}
  oncontextmenu={(e) => { if (!(e.target as HTMLElement)?.closest?.("input, textarea")) e.preventDefault(); }} />

{#snippet chip(tg: TabGroup)}
  <button class="tgchip" style:--tg={tg.color} title="Click to {tg.collapsed ? 'expand' : 'collapse'} · right-click for more"
          onclick={() => (tg.collapsed = !tg.collapsed)} oncontextmenu={(e) => openTabGroupCtx(tg.id, e)}>
    {tg.name}<span class="n">{tabs.filter((x) => x.groupId === tg.id).length}</span>
  </button>
{/snippet}

<div class={["app", { customTitlebar }]}>
  <!-- tab strip -->
  <header class="topbar" data-tauri-drag-region={customTitlebar ? "deep" : undefined}>
    <div class="brand">
      <img src="/wing.png" width="30" height="30" alt="" draggable="false" /><span class="brand-name">ChickenWing</span>
      <button class="side-btn" title="{pinned || peek ? 'Close' : 'Open'} the left bar (Ctrl+Shift+L)" aria-expanded={pinned || peek} onclick={toggleSide}><Icon name="sidebar" /></button>
    </div>
    <div class="tabs" inert={!!(overlay || dialog || moving || skippedExport)}>
      <button class={["tab", { active: activeTab === "hosts" }]} onclick={() => (activeTab = "hosts")}>
        <Icon name="hosts" size={14} />Hosts
      </button>
      <div class="tab-strip" data-tauri-drag-region="false">
        {#each tabs as t, i (t.id)}
          {#if tgOf(t) && tabs[i - 1]?.groupId !== t.groupId}
            {@render chip(tgOf(t)!)}
          {/if}
          {#if !tgOf(t)?.collapsed}
            <div class={["tab", { active: activeTab === t.id, ended: t.panes.every((p) => p.ended), grouped: !!tgOf(t) }]}
                 style:--tg={tgOf(t)?.color} role="tab" tabindex="0" {@attach activeTab === t.id ? revealTab : undefined}
                 onclick={() => (activeTab = t.id)} onkeydown={(e) => e.key === "Enter" && (activeTab = t.id)}
                 onauxclick={(e) => e.button === 1 && closeTab(t.id)} oncontextmenu={(e) => openTabCtx(t.id, e)}>
              <span class="dot" style:background={t.color}></span><span class="tab-title">{t.title}</span>{#if t.broadcast}<span class="bc" title="Cluck to all is on (typing goes to every pane)">📢</span>{/if}
              <button class="x" title="Close (Ctrl+Shift+W)" onclick={(e) => { e.stopPropagation(); closeTab(t.id); }}>×</button>
            </div>
          {/if}
        {/each}
      </div>
      <button class="tab add" title="Local terminal (Ctrl+Shift+T)" onclick={() => connect(null)}><Icon name="plus" /></button>
      <button class="tab mode" title={theme.mode === "dark" ? "Day theme" : "Night theme"} onclick={toggleTheme}>
        <Icon name={theme.mode === "dark" ? "sun" : "moon"} />
      </button>
    </div>
    {#if customTitlebar}<WindowControls />{/if}
  </header>

  <main>
    {#if peek && !pinned}<div class="side-shade" role="presentation" onclick={closePeek}></div>{/if}
    <aside class={["side", { over: !pinned, hidden: !pinned && !peek }]}>
      <div class="side-title">Groups
        <button class={["pin", { on: pinned }]} title={pinned ? "Unpin: the bar closes when you are done with it" : "Pin: keep the bar open"} aria-pressed={pinned} onclick={togglePin}><Icon name="pin" size={13} /></button>
      </div>
      <label class="side-opt"><input type="checkbox" bind:checked={sideHosts} />Show hosts</label>
      {#if sideHosts}
        <input class="side-search" placeholder="Find a host…" bind:value={sideQuery} spellcheck="false" autocapitalize="off"
               onkeydown={(e) => {
                 if (e.key === "Enter" && sideFound.length) { connectSide(sideFound[0]); sideQuery = ""; }
                 if (e.key === "Escape" && sideQuery) { e.stopPropagation(); sideQuery = ""; }
               }} />
      {/if}
      {#if sideHosts && sideQuery.trim()}
        {#each sideFound.slice(0, 60) as h (h.id)}
          {@render sideHost(h, 0)}
        {:else}
          <div class="side-none">No hosts match</div>
        {/each}
        {#if sideFound.length > 60}<div class="side-none">{sideFound.length - 60} more, keep typing</div>{/if}
      {:else}
        <button class={["g", { sel: selectedGroup === null }]} onclick={() => showGroup(null)}>
          <Icon name="hosts" />All hosts<span class="n">{store.hosts.length}</span>
        </button>
        {#each sources as src (src.id)}
          {#if src.id}
            <div class="source-row">
              <button class={["g", "source", { sel: selectedGroup === src.id }]} title={src.name} onclick={() => showGroup(src.id)}>
                <span class="caret" role="presentation" onclick={(e) => { e.stopPropagation(); flip(folded, src.id); }}>{folded.has(src.id) ? "▸" : "▾"}</span>
                <span class="group-name">{src.name}</span><span class="n">{src.count}</span>
              </button>
              {#if src.remote}
                <button class={["sync", { busy: syncing }]} title="Sync now: fetch the latest hosts from the server" aria-label="Sync with the server"
                        disabled={syncing} onclick={() => syncServer()}><Icon name="sync" size={13} /></button>
              {/if}
            </div>
          {/if}
          {#if !src.id || !folded.has(src.id)}
            {#each tree.filter((x) => src.remote === null || !!x.g.remote === src.remote) as { g, depth } (g.id)}
              {#if !hiddenInTree(g)}
                <button class={["g", { sel: selectedGroup === g.id }]} title={groupPath(g.id, store.groups)} style:padding-left="{10 + depth * 14}px"
                        onclick={() => clickGroup(g.id)} oncontextmenu={(e) => openGroupCtx(g.id, e)}>
                  {#if hasKids.has(g.id) || (sideHosts && hostsIn.has(g.id))}
                    <span class="caret" role="presentation" onclick={(e) => { e.stopPropagation(); clickCaret(g.id); }}>
                      {(hasKids.has(g.id) ? folded.has(g.id) : !opened.has(g.id)) ? "▸" : "▾"}</span>
                  {:else}<span class="caret"></span>{/if}
                  <span class="sw" style:background={g.color}></span><span class="group-name">{g.name}</span><span class="n">{counts.get(g.id) ?? 0}</span>
                </button>
                {#if sideHosts && opened.has(g.id)}
                  {#each hostsIn.get(g.id) ?? [] as h (h.id)}
                    {@render sideHost(h, depth + 1)}
                  {/each}
                {/if}
              {/if}
            {/each}
            {#if counts.get(src.none)}
              <button class={["g", { sel: selectedGroup === src.none }]} onclick={() => clickGroup(src.none)}>
                <span class="sw" style:background="#6b7280"></span>Ungrouped<span class="n">{counts.get(src.none)}</span>
              </button>
              {#if sideHosts && opened.has(src.none)}
                {#each hostsIn.get(src.none) ?? [] as h (h.id)}
                  {@render sideHost(h, 1)}
                {/each}
              {/if}
            {/if}
            {#if src.remote && !src.count && !tree.some((x) => x.g.remote)}
              <div class="side-none">Nothing shared with you yet. Add groups and hosts on the server's web page.</div>
            {/if}
          {/if}
        {/each}
      {/if}
      <button class="g add-group" onclick={() => { peek = false; newSubgroup(null); }}><Icon name="plus" />New group</button>
      <div class="side-foot">
        <button class="g" onclick={() => { peek = false; showLogins = true; }}><Icon name="key" />Saved logins<span class="n">{store.logins.length}</span></button>
        <button class="g" title="WireGuard inside ChickenWing, only for the sessions you pick" onclick={() => { peek = false; showVpns = true; }}><Icon name="shield" />VPNs<span class={["n", { "vpn-on": vpnLive.some((s) => s.connected) }]}>{vpnLive.length ? `${vpnLive.length} on` : store.vpns.length}</span></button>
        <button class="g" title="Commands to type into a terminal (Ctrl+Shift+P there)" onclick={() => { peek = false; showSnippets = true; }}><Icon name="snippet" />Snippets<span class="n">{store.snippets.length}</span></button>
        <button class="g" title="Ports through your hosts, without a terminal" onclick={() => { peek = false; showForwards = { host: null }; }}><Icon name="forward" />Port forwarding<span class={["n", { "vpn-on": forwardLive.some((s) => s.state === "on") }]}>{forwardLive.some((s) => s.state === "on") ? `${forwardLive.filter((s) => s.state === "on").length} on` : store.forwards.length}</span></button>
        <button class="g" title={cloudError || "Your hosts on all your computers, encrypted, over WebDAV or git"} onclick={() => { peek = false; showSync = true; }}><Icon name="cloud" />Sync<span class={["n", { bad: !!cloudError }]}>{store.sync ? (cloudBusy ? "…" : cloudError ? "failed" : "on") : ""}</span></button>
        {#if update}
          <button class="g update" title={update.install ? "Download, install and restart ChickenWing" : "Open the download page"}
                  disabled={updating !== false} onclick={runUpdate}>
            <Icon name="plus" />{updating === false ? (update.install ? "Update now" : "Update available") : `Updating${updating ? ` ${updating} %` : "…"}`}<span class="n">{update.version}</span>
          </button>
        {/if}
        <button class="g" onclick={() => { peek = false; showServer = true; }} title={store.server ? `${store.server.email} · ${store.server.url}` : "Share hosts with a team"}>
          <Icon name="hosts" />{store.server ? "Server" : "Connect to server"}
        </button>
        <button class="g" onclick={() => { peek = false; showAbout = true; }}><Icon name="info" />About and what's new</button>
      </div>
    </aside>
    <div class="stage">
    <!-- dashboard -->
    <section class={["dash", { hidden: activeTab !== "hosts" }]}>

      <div class={["content", { banding: !!band }]} role="presentation" bind:this={contentEl} onpointerdown={startBand}
           onclick={(e) => { if (!banded && !(e.target as HTMLElement).closest(".card, .toolbar")) sel.clear(); }}>
        <div class="toolbar">
          <h1 title={viewName}>{viewName}</h1>
          {#if !firstRun}
            <button class="primary" onclick={addHost}><Icon name="plus" />New host</button>
            <div class="menu-wrap" onfocusout={(e) => { if (e.relatedTarget instanceof Element && !e.currentTarget.contains(e.relatedTarget)) importMenu = false; }}
                 role="presentation" onkeydown={(e) => { if (e.key === "Escape") { importMenu = false; e.currentTarget.querySelector("button")?.focus(); } }}>
              <button class="ghost" aria-expanded={importMenu} onclick={() => (importMenu = !importMenu)}>Import / Export <Icon name="down" size={14} /></button>
              {#if importMenu}
                <div class="menu">
                  <button onclick={importSsh}>From ~/.ssh/config</button>
                  <button onclick={importSshFile}>From SSH config file…</button>
                  <button onclick={importCsv} title="Columns: Hostname (or Host, Address, IP), and optional Label, Group, Port, User, Tags">From CSV…</button>
                  <button onclick={importBackup}>From ChickenWing backup…</button>
                  <hr />
                  <button onclick={exportBackup}>Export hosts and logins…</button>
                  <button onclick={exportSsh}>Export to ~/.ssh/config…</button>
                </div>
              {/if}
            </div>
          {/if}
          <div class="search">
            <Icon name="search" />
            <input bind:this={searchEl} bind:value={query} aria-label="Search hosts" placeholder="Search hosts, IPs or tags…"
                   onkeydown={(e) => { if (e.key === "Enter" && flat.length) connect(flat[0]); if (e.key === "Escape") query = ""; }} />
            <kbd>Ctrl Shift K</kbd>
          </div>
        </div>

        {#if firstRun}
          <div class="welcome">
            <div class="welcome-intro">
              <img src="/wing.png" alt="" width="76" height="76" />
              <h2>Add your first host</h2>
              <p>Connect with your system OpenSSH, using your existing keys, agents and jump hosts.</p>
            </div>
            <div class="setup-actions">
              <button onclick={importSsh}><Icon name="terminal" size={20} /><span>Import SSH config<small>Read hosts from <code>~/.ssh/config</code></small></span><Icon name="arrow" /></button>
              <button onclick={importSshFile}><Icon name="file" size={20} /><span>Import another SSH config file<small>Choose any OpenSSH config; its hosts connect with <code>-F</code></small></span><Icon name="arrow" /></button>
              <button onclick={importCsv}><Icon name="file" size={20} /><span>Import CSV<small>Hostname, Label, Group, Port, User, Tags columns (a Termius export works too)</small></span><Icon name="arrow" /></button>
              <button onclick={importBackup}><Icon name="file" size={20} /><span>Import ChickenWing backup<small>Hosts, groups and logins from an export</small></span><Icon name="arrow" /></button>
              <button onclick={addHost}><Icon name="plus" size={20} /><span>Add a host manually<small>Enter a hostname, alias or IP</small></span><Icon name="arrow" /></button>
            </div>
          </div>
        {:else}
          {#each sections as s (s.id)}
            <div class="section">
              <h2><span class="sw" style:background={s.color}></span>{s.name}<span class="n">{s.hosts.length}</span></h2>
              <div class="grid">
                {#each s.hosts as h (h.id)}
                  {const address = $derived(target(effective(h, store.groups, store.logins)))}
                  {const vpn = $derived(vpnOf(h, store.groups, store.vpns))}
                  <div class={["card", { picked: sel.has(h.id), live: connectedIds.has(h.id) }]} role="button" tabindex="0" data-id={h.id}
                       title={connectedIds.has(h.id) ? "Connected · double-click for another session" : "Double-click to connect"}
                       onclick={(e) => clickCard(h, e)} oncontextmenu={(e) => openCtx(h, e)}
                       ondblclick={(e) => { if (!(e.target as HTMLElement).closest("button")) connect(h); }} onkeydown={(e) => { if (e.key === "Enter" && e.target === e.currentTarget) connect(h); }}>
                    <div class="avatar" style:--group-color={s.color}>
                      {initials(h.label)}{#if connectedIds.has(h.id)}<span class="live-dot"></span>{/if}
                    </div>
                    <div class="label" title={h.label}>{h.label}</div>
                    <div class="meta">
                      <div class="addr" title={address}>{address}</div>
                      {#if h.tags.length || vpn}
                        <div class="tags">
                          {#if vpn}<span class={["vpn", { on: vpnOn(vpn.id) && !vpn.off, off: vpn.off }]} title={vpn.off ? `The VPN ${vpn.name} is switched off: connects directly` : vpnOn(vpn.id) ? `Through the VPN ${vpn.name}, connected` : `Connects through the VPN ${vpn.name}`}><Icon name="shield" size={11} />{vpn.name}</span>{/if}
                          {#each h.tags as t}<span>{t}</span>{/each}
                        </div>
                      {/if}
                    </div>
                    <div class="card-actions">
                      <button class="icon" title="Connect" onclick={(e) => { e.stopPropagation(); connect(h); }}><Icon name="terminal" /></button>
                      <button class="icon" title={h.remote && !h.editable ? "Your login" : "Edit"} onclick={(e) => { e.stopPropagation(); editing = h; }}><Icon name="edit" size={14} /></button>
                    </div>
                  </div>
                {/each}
              </div>
            </div>
          {:else}
            <div class="no-hosts">
              {#if query.trim()}
                <Icon name="search" size={26} />
                <h2>No matching hosts</h2>
                <p>No hosts match “{query.trim()}” in this view.</p>
                <button class="ghost" onclick={() => { query = ""; searchEl.focus(); }}>Clear search</button>
              {:else}
                <Icon name="hosts" size={26} />
                <h2>This group is empty</h2>
                <button class="ghost" onclick={addHost}>Add a host</button>
              {/if}
            </div>
          {/each}
        {/if}
      </div>
    </section>

    <!-- terminals (kept alive while hidden): one flat list keyed by pane, so a pane can move
         to another tab (bring a tab in, pop a pane out) without restarting its session -->
    <section class={["termwrap", "panes", { hidden: !activeT }]}>
      {#each paneList as p (p.id)}
        {#if tabOfPane.get(p.id)}{@render paneView(tabOfPane.get(p.id)!, p)}{/if}
      {/each}
      {#if activeT}
        {#each layouts.get(activeT.id)?.dividers ?? [] as d (d.node)}
          <div class={["divider", d.dir]} role="separator" aria-orientation={d.dir === "row" ? "vertical" : "horizontal"}
               style:left={pct(d.rect.x)} style:top={pct(d.rect.y)}
               style:width={d.dir === "row" ? null : pct(d.rect.w)} style:height={d.dir === "col" ? null : pct(d.rect.h)}
               onpointerdown={(e) => dragDivider(activeT!, d, e)}></div>
        {/each}
      {/if}
    </section>
    </div>
  </main>
</div>

{#snippet sideHost(h: Host, depth: number)}
  <button class="g host" title="{h.label} · {h.address} · right-click to open beside" style:padding-left="{24 + depth * 14}px"
          onclick={() => connectSide(h)} oncontextmenu={(e) => openSideCtx(h, e)}>
    <span class={["live", { on: connectedIds.has(h.id) }]}></span><span class="group-name">{h.label}</span>
  </button>
{/snippet}

{#if hctx}
  <div class="ctx" role="menu" tabindex="-1" style:left="{hctx.x}px" style:top="{hctx.y}px"
       onclick={(e) => e.stopPropagation()} onkeydown={(e) => e.key === "Escape" && (hctx = null)}>
    <button role="menuitem" onclick={() => connectSide(hctx!.h)}>Connect in a new tab</button>
    {#if activeTab !== "hosts"}
      <button role="menuitem" onclick={() => connectSide(hctx!.h, true)}>Open beside</button>
    {/if}
    <button role="menuitem" onclick={() => { const h = hctx!.h; hctx = null; peek = false; openFiles(h); }}>Files (SFTP)</button>
  </div>
{/if}

{#snippet paneView(t: Tab, p: Pane)}
  <div class={["pane", { focused: t.panes.length > 1 && t.focus === p.id, single: t.panes.length === 1, bc: t.broadcast, hidden: activeTab !== t.id }]} role="presentation"
       style:left={pct(rectOf(t, p).x)} style:top={pct(rectOf(t, p).y)}
       style:width={pct(rectOf(t, p).w)} style:height={pct(rectOf(t, p).h)}
       onfocusin={() => (t.focus = p.id)} onmousedown={() => (t.focus = p.id)}>
    {#if t.panes.length > 1}
      <div class="pane-head">
        <span class="dot" style:background={p.ended ? "#6b7280" : colorOf(p.host)}></span>
        <span class="pane-title">{p.files ? "Files · " : ""}{p.host?.label ?? "Local"}</span>
        {#if p.host}<span class="pane-addr">{target(effective(p.host, store.groups, store.logins))}{vpnNote(p.host)}</span>{/if}
        <span class="spacer"></span>
        <button class={["icon", "small", { on: t.broadcast }]} title="Cluck to all: type in every pane (Ctrl+Shift+B)" onclick={() => toggleBroadcast(t)}>📢</button>
        <button class="icon small" title="Pop out into its own tab (stays connected)" onclick={() => popOut(t.id, p.id)}>⇱</button>
        <button class="icon small" title="Hatch right (split right) · Ctrl+Shift+D" onclick={() => { t.focus = p.id; addPane(t.id, p.host, "row"); }}>◫</button>
        <button class="icon small" title="Hatch below (split down) · Ctrl+Shift+S" onclick={() => { t.focus = p.id; addPane(t.id, p.host, "col"); }}>⊟</button>
        <button class="x" title="Close pane (Ctrl+Shift+W)" onclick={() => closePane(t.id, p.id)}>×</button>
      </div>
    {/if}
    <div class="pane-body">
      {#if p.files && p.host}
        <Files host={p.host} groups={$state.snapshot(store.groups) as Group[]} logins={$state.snapshot(store.logins) as Login[]} visible={activeTab === t.id} active={activeTab === t.id && t.focus === p.id} />
      {:else}
      <Terminal host={p.host} groups={$state.snapshot(store.groups) as Group[]} logins={$state.snapshot(store.logins) as Login[]} active={activeTab === t.id && t.focus === p.id}
                paneId={p.id} broadcastTo={() => (t.broadcast ? t.panes.filter((x) => !x.ended && !x.files).map((x) => x.id) : null)}
                onexit={(code) => { p.ended = true; if (code === 0) closePane(t.id, p.id); }}
                onclose={() => closePane(t.id, p.id)} />
      {/if}
    </div>
  </div>
{/snippet}

{#if editing}
  {#key editing.id}
  <HostEditor host={editing} groups={store.groups} logins={store.logins} vpns={store.vpns} onsave={saveHost} toServer={newToServer}
              isNew={!store.hosts.some((x) => x.id === editing?.id)} server={store.server ? store.server.url.replace(/^https?:\/\//, "") : null} oncancel={() => (editing = null)}
              ondelete={store.hosts.some((x) => x.id === editing?.id) ? deleteHost : null} />
  {/key}
{/if}

{#if ctx && picked.length}
  <div class="ctx" style:left="{ctx.x}px" style:top="{ctx.y}px" role="menu" tabindex="-1"
       onclick={(e) => e.stopPropagation()} onkeydown={(e) => e.key === "Escape" && (ctx = null)}>
    {#if picked.length > 1}
      <button onclick={tabGroupPicked}>▶ Open {picked.length} as a Flock <span class="sub">tab group</span></button>
      <button onclick={coopPicked}>🐔 Open {picked.length} in a Coop <span class="sub">one tab, split grid</span></button>
    {:else}
      <button onclick={connectPicked}>▶ Connect</button>
    {/if}
    {#if picked.length === 1}
      <button onclick={() => { ctx = null; openFiles(picked[0]); }}>📁 Files <span class="sub">SFTP</span></button>
      <button onclick={() => { ctx = null; showForwards = { host: picked[0].id }; }}>⇄ Forward a port…</button>
      <button onclick={editPicked}>{pickedLocked ? "🔑 Your login…" : "✎ Edit"}</button>
    {/if}
    {#if !pickedShared}<button onclick={movePicked}>⇢ Move{picked.length > 1 ? ` ${picked.length}` : ""} to group…</button>{/if}
    <button onclick={duplicatePicked}>⧉ {pickedShared ? "Copy to this computer" : "Duplicate"}{picked.length > 1 ? ` (${picked.length})` : ""}</button>
    {#if !pickedLocked}
      <hr />
      <button class="danger" onclick={deletePicked}>🗑 Delete{picked.length > 1 ? ` ${picked.length}` : ""}</button>
    {/if}
  </div>
{/if}

{#if gctx}
  <div class="ctx" style:left="{gctx.x}px" style:top="{gctx.y}px" role="menu" tabindex="-1"
       onclick={(e) => e.stopPropagation()} onkeydown={(e) => e.key === "Escape" && (gctx = null)}>
    {#if groupById.get(gctx.gid)?.remote}
      <!-- shared: the server owns it; here only your login, and adding hosts if you may -->
      <button onclick={editGroup}>🔑 Your login for this group…</button>
      {#if groupById.get(gctx.gid)?.editable}
        <button onclick={() => { selectedGroup = gctx!.gid; activeTab = "hosts"; gctx = null; addHost(); }}>＋ New host on the server…</button>
      {/if}
    {:else}
      <button onclick={editGroup}>✎ Edit / move group & login defaults…</button>
      <button onclick={() => newSubgroup(gctx?.gid ?? null)}>＋ New subgroup…</button>
      <hr />
      <button onclick={() => deleteGroup(false)}>Delete group (keep its hosts)</button>
      <button class="danger" onclick={() => deleteGroup(true)}>🗑 Delete group and its {gn} hosts</button>
    {/if}
  </div>
{/if}

{#if tctx && tctxTab}
  <div class="ctx" style:left="{tctx.x}px" style:top="{tctx.y}px" role="menu" tabindex="-1"
       onclick={(e) => e.stopPropagation()} onkeydown={(e) => e.key === "Escape" && (tctx = null)}>
    <button onclick={() => tabAction("dup")}>⧉ Duplicate tab</button>
    <button onclick={() => tabAction("right")}>🐣 Hatch right <kbd>Ctrl+Shift+D</kbd></button>
    <button onclick={() => tabAction("down")}>🐣 Hatch below <kbd>Ctrl+Shift+S</kbd></button>
    <button onclick={() => tabAction("add")}>＋ Hatch another host…</button>
    {#if tabs.length > 1}
      <div class="ctx-label">Bring an open tab in, still connected</div>
      <div class="bring">
        {#each tabs.filter((x) => x.id !== tctxTab.id) as o (o.id)}
          <div class="bring-row">
            <button class="bring-name" title="Bring {o.title} in, to the right" onclick={() => tabAction("dup", o.id, "row")}>
              <span class="dot" style:background={o.color}></span>{o.title}
            </button>
            <button class="bring-dir" title="To the right" onclick={() => tabAction("dup", o.id, "row")}>◫</button>
            <button class="bring-dir" title="Below" onclick={() => tabAction("dup", o.id, "col")}>⊟</button>
          </div>
        {/each}
      </div>
    {/if}
    {#if focusedHost(tctxTab)}<button onclick={() => tabAction("files")}>📁 Files beside <kbd>Ctrl+Shift+F</kbd></button>{/if}
    <button onclick={() => tabAction("snippet")}>⌨ Snippet… <kbd>Ctrl+Shift+P</kbd></button>
    {#if tctxTab.panes.length > 1}
      <button onclick={() => tabAction("broadcast")}>📢 {tctxTab.broadcast ? "Stop Cluck to all" : "Cluck to all"} <kbd>Ctrl+Shift+B</kbd></button>
    {/if}
    <button onclick={() => tabAction("rename")}>✎ Rename…</button>
    <hr />
    <button onclick={() => tabAction("others")}>Close other tabs</button>
    <button class="danger" onclick={() => tabAction("close")}>Close tab</button>
  </div>
{/if}

{#if tgctx}
  <div class="ctx" style:left="{tgctx.x}px" style:top="{tgctx.y}px" role="menu" tabindex="-1"
       onclick={(e) => e.stopPropagation()} onkeydown={(e) => e.key === "Escape" && (tgctx = null)}>
    <button onclick={() => tabGroupAction("ungroup")}>Scatter the Flock <span class="sub">ungroup</span></button>
    <button class="danger" onclick={() => tabGroupAction("close")}>Close the whole Flock</button>
  </div>
{/if}

{#if dialog}
  <div class="modal-bg" role="presentation" onclick={() => (dialog = null)}>
    <div class="modal" role="dialog" tabindex="-1" onclick={(e) => e.stopPropagation()} onkeydown={(e) => e.stopPropagation()}>
      {#if dialog.kind === "rename"}
        <h4>Rename tab</h4>
        <!-- svelte-ignore a11y_autofocus -->
        <input autofocus bind:value={dialog.text} placeholder="Empty = automatic name"
               onkeydown={(e) => { if (e.key === "Enter") dialogRename(); if (e.key === "Escape") dialog = null; }} />
      {:else if dialog.kind === "snippet"}
        <h4>Type a snippet{tabs.find((x) => x.id === dialog?.tid)?.broadcast ? " into every pane" : ""}</h4>
        <input {@attach focusNow} bind:value={dialog.text} placeholder="Search snippets…"
               onkeydown={(e) => { if (e.key === "Enter" && dialogSnippets.length) { e.preventDefault(); sendSnippet(dialogSnippets[0]); } if (e.key === "Escape") { dialog = null; refocusTerm(); } }} />
        <div class="pick">
          {#each dialogSnippets as s (s.id)}
            <button title={s.text} onclick={() => sendSnippet(s)}>{s.name}<span class="pane-addr snip">{s.text.split("\n")[0]}</span>{#if s.run}<span class="n">↵</span>{/if}</button>
          {/each}
        </div>
      {:else}
        <h4>Hatch another host (split right)</h4>
        <!-- svelte-ignore a11y_autofocus -->
        <input autofocus bind:value={dialog.text} placeholder="Search hosts…"
               onkeydown={(e) => { if (e.key === "Enter" && dialogHosts.length) dialogPick(dialogHosts[0]); if (e.key === "Escape") dialog = null; }} />
        <div class="pick">
          {#each dialogHosts as h (h.id)}
            <button onclick={() => dialogPick(h)}>
              <span class="dot" style:background={colorOf(h)}></span>{h.label}<span class="pane-addr">{target(h)}</span>
            </button>
          {/each}
        </div>
      {/if}
    </div>
  </div>
{/if}

{#if moving}
  <div class="modal-bg" role="presentation" onclick={() => (moving = null)}>
    <div class="modal" role="dialog" tabindex="-1" onclick={(e) => e.stopPropagation()}
         onkeydown={(e) => { e.stopPropagation(); if (e.key === "Escape") moving = null; }}>
      <h4>Move {moving.length} host{moving.length > 1 ? "s" : ""} to…</h4>
      <div class="pick">
        <button onclick={() => moveTo(null)}><span class="dot" style:background="#6b7280"></span>Ungrouped</button>
        {#each tree as { g, depth } (g.id)}
          <button onclick={() => moveTo(g.id)} style:padding-left="{8 + depth * 16}px">
            <span class="dot" style:background={g.color}></span>{g.name}
          </button>
        {/each}
      </div>
    </div>
  </div>
{/if}

{#if importing}
  <ImportPreview source={importing.source} rows={importing.rows} sharedGroup={importing.sharedGroup}
                 onimport={applyImport} onclose={() => (importing = null)} />
{/if}

{#if showVpns}
  <VpnEditor vpns={store.vpns} live={vpnLive} ondisconnect={disconnectVpn} usage={vpnUsage} onstore={(s) => (store = s)} onswitch={switchVpn} onrename={renameVpn} onclose={() => (showVpns = false)} />
{/if}
{#if showAbout}
  <About onclose={() => (showAbout = false)} />
{/if}
{#if showServer}
  <ServerDialog link={store.server ?? null} onstore={(s) => (store = s)} onsync={() => syncServer()} {say} onclose={() => (showServer = false)} />
{/if}

{#if showSnippets}
  <SnippetsEditor snippets={store.snippets} onsave={(s) => { store.snippets = s; persist(); }} onclose={() => { showSnippets = false; refocusTerm(); }} />
{/if}
{#if showForwards}
  <ForwardsEditor forwards={store.forwards} hosts={store.hosts} live={forwardLive} startHost={showForwards.host} onsave={(f) => { store.forwards = f; persist(); }}
                  onstart={startForward} onstop={(id) => api.forwardStop(id)} onopen={(u) => openUrl(u).catch((e) => say(`${e}`))} onclose={() => (showForwards = null)} />
{/if}
{#if showSync}
  <SyncDialog link={store.sync ? { ...store.sync, synced: lastSync } : null} busy={cloudBusy} problem={cloudError} onsync={() => cloudSync()}
              onsetup={(s) => { store = s; lastSync = 0; localStorage.removeItem("sync-last"); cloudSync(); }}
              onstore={(s) => { store = s; cloudError = ""; showSync = false; say("Sync is off on this computer"); }} onclose={() => (showSync = false)} />
{/if}
{#if confirming}
  <div class="modal-bg" role="presentation" onclick={() => (confirming = null)}>
    <div class="modal" role="alertdialog" tabindex="-1" onclick={(e) => e.stopPropagation()} onkeydown={(e) => { e.stopPropagation(); if (e.key === "Escape") confirming = null; }}>
      <p class="modal-text">{confirming.text}</p>
      <div class="modal-actions">
        <button class="ghost" {@attach focusNow} onclick={() => (confirming = null)}>Cancel</button>
        <button class={confirming.action === "Delete" ? "danger" : "primary"} onclick={() => { const run = confirming?.run; confirming = null; run?.(); }}>{confirming.action}</button>
      </div>
    </div>
  </div>
{/if}
{#if skippedExport}
  <div class="modal-bg" role="presentation" onclick={() => (skippedExport = null)}>
    <div class="modal" role="dialog" tabindex="-1" onclick={(e) => e.stopPropagation()} onkeydown={(e) => { e.stopPropagation(); if (e.key === "Escape") skippedExport = null; }}>
      <h4>Exported {plural(skippedExport.hosts, "host")}, {skippedExport.skipped.length} left out</h4>
      <div class="modal-list">{#each skippedExport.skipped as s, i (i)}<div>{s}</div>{/each}</div>
      <div class="modal-actions">
        <button class="ghost" {@attach focusNow} onclick={() => (skippedExport = null)}>Close</button>
      </div>
    </div>
  </div>
{/if}
{#if asks.length}
  {#key asks[0].id}<AskDialog ask={asks[0]} onanswer={answerAsk} />{/key}
{/if}

{#if showLogins}
  <LoginsEditor logins={store.logins} usage={loginUsage} onsave={saveLogins} onclose={() => (showLogins = false)} />
{/if}

{#if editingGroup}
  {#key editingGroup.id}
    <GroupEditor group={editingGroup} groups={store.groups} logins={store.logins} vpns={store.vpns} hostCount={counts.get(editingGroup.id) ?? 0} onsave={saveGroup}
                 oncancel={() => (editingGroup = null)} />
  {/key}
{/if}

{#if band}
  <div class="band" style:left="{band.x}px" style:top="{band.y}px" style:width="{band.w}px" style:height="{band.h}px"></div>
{/if}

{#if toast}
  <div class="toast">{toast}{#if undo}<button class="undo" onclick={undoDelete}>Undo</button>{/if}</div>
{/if}

<style>
  :global(:root) {
    --tabbar-height: 47px;
    --bg: #14161c; --panel: #1b1e26; --panel2: #222632; --line: #2c3140;
    --text: #e6e9ef; --muted: #b1b8c5; --faint: #909aa9; --accent: #f2994a; --accent2: #ffb877;
    --tabbar: #101217; --hover: #ffffff08; --hover2: #ffffff10; --chip: #ffffff0d; --shadow: #0008;
    --tint: #f2994a1f; --term-bg: #14161c;
    color-scheme: dark;
  }
  :global(:root[data-theme="light"]) {
    --bg: #f7f6f3; --panel: #ffffff; --panel2: #ffffff; --line: #deddd7;
    --text: #22252b; --muted: #515966; --faint: #656c76; --accent: #ed8d40; --accent2: #f5a159;
    --tabbar: #f2f1ed; --hover: #00000008; --hover2: #0000000d; --chip: #0000000a; --shadow: #0002;
    --tint: #e07b2822; --term-bg: #fbfaf7;
    color-scheme: light;
  }
  :global(html, body) { margin: 0; height: 100%; background: var(--bg); color: var(--text);
    font-family: Inter, "Segoe UI", system-ui, -apple-system, sans-serif; font-size: 14px; overflow: hidden; }
  :global(button) { font: inherit; color: inherit; cursor: pointer; }
  :global(button:focus-visible), :global(a:focus-visible) { outline: 2px solid var(--text); outline-offset: -2px; }
  :global(input, select, textarea) { font: inherit; color: var(--text); background: var(--bg); border: 1px solid var(--line);
    border-radius: 7px; padding: 8px 10px; outline: none; }
  :global(input:focus, select:focus, textarea:focus) { border-color: var(--accent); }
  :global(.primary) { background: var(--accent); color: #1a1206; border: 0; border-radius: 7px; padding: 8px 14px; font-weight: 600; }
  :global(.primary:hover) { background: var(--accent2); }
  :global(.ghost) { background: transparent; border: 1px solid var(--line); border-radius: 7px; padding: 8px 12px; }
  :global(.ghost:hover) { border-color: var(--muted); }
  :global(.danger) { background: transparent; border: 1px solid #eb575766; color: #ff8a8a; border-radius: 7px; padding: 8px 12px; }

  .app { --sidebar-width: 216px; display: flex; flex-direction: column; height: 100vh; }
  .hidden { display: none !important; }

  .topbar { display: flex; align-items: stretch; gap: 2px; background: var(--tabbar); border-bottom: 1px solid var(--line);
    box-sizing: border-box; height: var(--tabbar-height); flex-shrink: 0; user-select: none; -webkit-user-select: none; }
  .tabs { display: flex; gap: 2px; flex: 1; min-width: 0; }
  .customTitlebar .tabs[inert] { opacity: .5; }
  .tab-strip { display: flex; gap: 2px; min-width: 0; overflow-x: auto; scrollbar-width: thin; }
  .tab-strip > .tab { min-width: 76px; }
  .tabs > .tab, .tgchip { flex: none; }
  .app:not(.customTitlebar) .topbar { padding-right: 8px; }
  /* an undecorated window has no frame of its own: draw one, so it does not melt into a light window behind it */
  .app.customTitlebar::after { content: ""; position: fixed; inset: 0; z-index: 1000; border: 1px solid #000; pointer-events: none; }
  /* Editors and their backdrops must leave the window controls and drag area accessible. */
  .customTitlebar ~ :global(.sheet), .customTitlebar ~ :global(.backdrop), .customTitlebar ~ .modal-bg { top: var(--tabbar-height); }
  .brand { box-sizing: border-box; display: flex; align-items: center; gap: 9px; width: var(--sidebar-width); flex: none;
    padding: 0 10px 0 14px; border-right: 1px solid var(--line); font-size: 15px; font-weight: 700; letter-spacing: -.035em; }
  .tab { display: flex; align-items: center; gap: 8px; padding: 0 12px; background: transparent; border: 0;
    border-bottom: 2px solid transparent; color: var(--muted); white-space: nowrap; max-width: 220px; font-size: 13px; }
  .tab:hover { color: var(--text); background: var(--hover); }
  .tab.active { color: var(--text); border-bottom-color: var(--accent); background: var(--bg); }
  .tab-title, .group-name, .toolbar h1 { overflow: hidden; white-space: nowrap; text-overflow: ellipsis; }
  .tab-title { min-width: 0; }
  .tab.ended { opacity: .55; }
  .tab.add { font-size: 18px; padding: 0 12px; }
  .tab.mode { margin-left: auto; font-size: 16px; padding: 0 14px; }
  .dot { width: 8px; height: 8px; border-radius: 50%; flex-shrink: 0; }
  .x { border: 0; background: transparent; color: var(--faint); font-size: 16px; padding: 0 2px; line-height: 1; }
  .x:hover { color: var(--text); }

  main { flex: 1; min-height: 0; position: relative; display: flex; }
  .stage { flex: 1; min-width: 0; position: relative; }
  .side.over { position: absolute; top: 0; bottom: 0; left: 0; z-index: 12; box-shadow: 8px 0 24px var(--shadow); }
  .side-shade { position: absolute; inset: 0; z-index: 11; }
  .side-btn, .pin { margin-left: auto; display: flex; background: transparent; border: 0; border-radius: 6px; padding: 5px; color: var(--muted); }
  .side-btn:hover, .pin:hover { background: var(--hover2); color: var(--text); }
  .pin { padding: 3px; }
  .pin.on { color: var(--accent); }
  .brand-name { overflow: hidden; white-space: nowrap; }
  .termwrap { position: absolute; inset: 0; }
  .panes { background: var(--tabbar); }
  .pane { position: absolute; display: flex; flex-direction: column; min-width: 0; min-height: 0; background: var(--term-bg);
    border: 1px solid var(--line); box-sizing: border-box; }
  .pane.single { border: 0; }
  .pane.bc:not(.single) { border-color: #eb575788; }
  .divider { position: absolute; z-index: 3; }
  .divider.row { width: 8px; margin-left: -4px; cursor: col-resize; }
  .divider.col { height: 8px; margin-top: -4px; cursor: row-resize; }
  .divider:hover { background: #f2994a55; }
  .icon.small { font-size: 12px; padding: 1px 5px; opacity: .7; }
  .icon.small:hover, .icon.small.on { opacity: 1; }
  .icon.small.on { background: #eb575733; }
  .pane-head .spacer { flex: 1; }
  .bc { margin-left: 4px; font-size: 11px; }
  .tgchip { align-self: center; margin: 0 2px 0 8px; padding: 3px 9px; border-radius: 10px; border: 0; font-size: 11px; font-weight: 700;
    background: var(--tg); color: #14161c; cursor: pointer; display: flex; gap: 6px; align-items: center; }
  .tgchip .n { opacity: .65; }
  .tab.grouped { box-shadow: inset 0 -2px 0 var(--tg); }
  .pane.focused { border-color: var(--accent); }
  .pane-head { display: flex; align-items: center; gap: 8px; padding: 4px 8px; font-size: 12px; color: var(--muted);
    border-bottom: 1px solid var(--line); background: var(--panel); }
  .pane-title { color: var(--text); font-weight: 600; }
  .pane-addr { color: var(--faint); font-family: monospace; font-size: 11px; margin-left: 6px; }
  .pane-body { position: relative; flex: 1; min-height: 0; }
  .pane-body > :global(.term) { position: absolute; inset: 0; }
  .ctx .sub { font-size: 10px; color: var(--faint); margin-left: 6px; }
  .ctx kbd { float: right; margin-left: 12px; font-size: 10px; color: var(--faint); }
  .modal-bg { position: fixed; inset: 0; background: #0006; z-index: 60; display: flex; justify-content: center; align-items: flex-start; padding-top: 12vh; }
  .modal { width: 460px; background: var(--panel2); border: 1px solid var(--line); border-radius: 10px; padding: 14px;
    box-shadow: 0 20px 50px var(--shadow); }
  .modal h4 { margin: 0 0 10px; font-size: 14px; }
  .modal input { width: 100%; box-sizing: border-box; padding: 9px 10px; border-radius: 7px; border: 1px solid var(--line);
    background: var(--bg); color: var(--text); font-size: 14px; }
  .modal-text { margin: 0; line-height: 1.5; overflow-wrap: anywhere; }
  .modal-actions { display: flex; justify-content: flex-end; gap: 8px; margin-top: 14px; }
  .modal-list { max-height: 45vh; overflow: auto; font-size: 12px; line-height: 1.6; color: var(--muted); overflow-wrap: anywhere; }
  .snip { min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .n.bad { color: #eb5757; }
  .pick { margin-top: 8px; max-height: 50vh; overflow: auto; display: flex; flex-direction: column; }
  .pick button { display: flex; align-items: center; gap: 8px; background: transparent; border: 0; padding: 7px 8px;
    border-radius: 6px; text-align: left; color: var(--text); }
  .pick button:hover, .pick button:first-child { background: var(--hover2); }

  .dash { display: flex; height: 100%; }
  .side { box-sizing: border-box; width: var(--sidebar-width); flex-shrink: 0; background: var(--panel); border-right: 1px solid var(--line);
    padding: 22px 10px 10px; overflow-y: auto; display: flex; flex-direction: column; gap: 3px; }
  .side-title { display: flex; align-items: center; font-size: 10px; font-weight: 650; text-transform: uppercase; letter-spacing: .12em; color: var(--faint); padding: 4px 10px 8px; }
  .g { display: flex; align-items: center; gap: 10px; background: transparent; border: 0; border-radius: 7px;
    padding: 8px 10px; text-align: left; color: var(--muted); font-size: 13px; min-height: 34px; flex-shrink: 0; }
  .g:hover { background: var(--hover); color: var(--text); }
  .g.sel { background: var(--tint); color: var(--text); font-weight: 600; }
  .sw { width: 8px; height: 8px; border-radius: 50%; flex-shrink: 0; }
  .caret { width: 12px; flex-shrink: 0; font-size: 10px; color: var(--faint); text-align: center; }
  .caret:hover { color: var(--text); }
  .side-opt { display: flex; align-items: center; gap: 8px; padding: 2px 10px 6px; font-size: 12px; color: var(--muted); cursor: pointer; }
  .side-opt input { margin: 0; accent-color: var(--accent); }
  .side-search { flex-shrink: 0; min-width: 0; margin-bottom: 4px; padding: 7px 10px; border-radius: 7px; border: 1px solid var(--line);
    background: var(--bg); color: var(--text); font-size: 13px; }
  .side-none { padding: 6px 10px; font-size: 12px; color: var(--faint); }
  .g.host { min-height: 28px; padding-top: 5px; padding-bottom: 5px; font-size: 12px; }
  span.live { width: 6px; height: 6px; border-radius: 50%; flex-shrink: 0; }
  span.live.on { background: #6fcf97; }
  .source-row { display: flex; align-items: center; gap: 2px; margin-top: 10px; }
  .source-row .source { flex: 1; min-width: 0; }
  .sync { display: flex; flex-shrink: 0; padding: 6px; background: transparent; border: 0; border-radius: 6px; color: var(--muted); }
  .sync:hover { background: var(--hover2); color: var(--text); }
  .sync.busy :global(svg) { animation: spin .8s linear infinite; }
  @keyframes spin { to { transform: rotate(360deg); } }
  .g.source { gap: 6px; font-size: 11px; font-weight: 700; text-transform: uppercase; letter-spacing: .06em; }
  .g.add-group { margin-top: 6px; color: var(--muted); }
  .n { margin-left: auto; font-size: 11px; color: var(--faint); }
  .side-foot { margin-top: auto; padding-top: 16px; }
  .side-foot .g { width: 100%; }
  .side-foot .update { color: var(--accent); font-weight: 600; }

  .content { flex: 1; min-width: 0; overflow-y: auto; padding: 0 clamp(18px, 2.5vw, 40px) 28px; }
  .toolbar { display: grid; grid-template-columns: minmax(0, 1fr) auto auto; gap: 14px 8px; align-items: center;
    margin-bottom: 12px; position: sticky; top: 0; background: var(--bg); padding: 20px 0 12px; z-index: 2; }
  .toolbar h1 { margin: 0; font-size: 25px; line-height: 36px; letter-spacing: -.035em; }
  .toolbar .primary, .toolbar .ghost { display: inline-flex; gap: 6px; align-items: center; justify-content: center; min-height: 36px; }
  .toolbar .ghost { background: var(--panel); }
  .search { grid-column: 1 / -1; display: flex; align-items: center; gap: 9px; background: var(--panel); border: 1px solid var(--line);
    border-radius: 8px; padding: 0 12px; color: var(--faint); }
  .search:focus-within { border-color: var(--accent); }
  .search input { min-width: 0; flex: 1; border: 0; background: transparent; padding: 10px 0; }
  .search input::placeholder { color: var(--faint); }
  .search kbd { border: 1px solid var(--line); border-radius: 4px; padding: 2px 6px; font-size: 10px; white-space: nowrap; }
  .menu-wrap { position: relative; }
  .menu { position: absolute; right: 0; top: 110%; background: var(--panel2); border: 1px solid var(--line); border-radius: 8px;
    padding: 4px; display: flex; flex-direction: column; min-width: 190px; z-index: 5; box-shadow: 0 10px 30px var(--shadow); }
  .menu button { background: transparent; border: 0; text-align: left; padding: 8px 10px; border-radius: 6px; }
  .menu button:hover { background: var(--hover2); }
  .menu hr { border: 0; border-top: 1px solid var(--line); margin: 4px 2px; }

  .section { margin-bottom: 22px; }
  .section h2 { display: flex; align-items: center; gap: 8px; font-size: 14px; font-weight: 600;
    color: var(--text); margin: 0 0 10px; overflow-wrap: anywhere; }
  .section h2 .n { margin-left: 0; background: var(--chip); border-radius: 5px; padding: 1px 6px; font-variant-numeric: tabular-nums; }
  .grid { display: grid; grid-template-columns: repeat(auto-fill, minmax(min(270px, 100%), 1fr)); gap: 10px; }
  .card { display: grid; grid-template-columns: auto minmax(0, 1fr) auto; grid-template-areas: "avatar label actions" "meta meta meta";
    align-content: start; align-items: center; gap: 8px; background: var(--panel); border: 1px solid var(--line);
    border-radius: 10px; padding: 12px 14px; cursor: default; transition: border-color .12s; min-width: 0; }
  .card:hover { border-color: var(--faint); }
  .card:focus { outline: none; }
  .card:focus-visible { outline: 2px solid var(--accent); }
  .card { user-select: none; }
  .content.banding { user-select: none; cursor: crosshair; }
  .band { position: fixed; z-index: 50; pointer-events: none; border: 1px solid var(--accent); background: var(--tint); border-radius: 3px; }
  .card.picked { border-color: var(--accent); background: var(--tint); }
  .card.live { border-color: #27ae6099; }
  .card.live.picked { border-color: var(--accent); }
  .avatar { position: relative; }
  .live-dot { position: absolute; right: -3px; top: -3px; width: 10px; height: 10px; border-radius: 50%;
    background: #6fcf97; border: 2px solid var(--panel); animation: pulse 2s ease-in-out infinite; }
  @keyframes pulse { 50% { box-shadow: 0 0 0 4px #6fcf9733; } }
  .ctx { position: fixed; z-index: 50; min-width: 180px; background: var(--panel2); border: 1px solid var(--line);
    border-radius: 8px; padding: 4px; box-shadow: 0 10px 30px var(--shadow); display: flex; flex-direction: column; }
  .ctx button { background: transparent; border: 0; text-align: left; padding: 7px 10px; border-radius: 6px; color: var(--text); }
  .ctx button:hover { background: var(--hover2); }
  .ctx .danger { color: #eb5757; }
  .ctx hr { border: 0; border-top: 1px solid var(--line); margin: 4px 2px; }
  .ctx-label { font-size: 10px; text-transform: uppercase; letter-spacing: .04em; color: var(--faint); padding: 8px 10px 3px; }
  .bring { max-height: 220px; overflow-y: auto; display: flex; flex-direction: column; }
  .bring-row { display: flex; align-items: center; }
  .ctx .bring-name { flex: 1; min-width: 0; display: flex; align-items: center; gap: 7px; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .bring-name .dot { width: 7px; height: 7px; border-radius: 50%; flex: none; }
  .ctx .bring-dir { padding: 7px 8px; color: var(--muted); }
  .toast .undo { margin-left: 12px; background: transparent; border: 0; color: var(--accent); font-weight: 600; cursor: pointer; }
  .avatar { grid-area: avatar; width: 32px; height: 32px; border-radius: 8px; display: grid; place-items: center; font-weight: 700;
    font-size: 12px; background: color-mix(in srgb, var(--group-color) 20%, var(--panel)); color: color-mix(in srgb, var(--group-color) 40%, var(--text)); }
  .meta { grid-area: meta; min-width: 0; }
  .label { grid-area: label; font-weight: 600; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  .addr { font-size: 12px; color: var(--muted); white-space: nowrap; overflow: hidden; text-overflow: ellipsis;
    font-family: "JetBrains Mono", monospace; }
  .tags { display: flex; gap: 4px; margin-top: 7px; flex-wrap: wrap; }
  .tags .vpn { display: inline-flex; align-items: center; gap: 3px; }
  .tags .vpn.off { text-decoration: line-through; opacity: .6; }
  .tags .vpn.on, .n.vpn-on { color: #27ae60; }
  .tags span { font-size: 11px; background: var(--chip); color: var(--muted); padding: 1px 6px; border-radius: 4px; overflow-wrap: anywhere; }
  .card-actions { grid-area: actions; display: flex; }
  .card-actions .icon { display: grid; place-items: center; width: 26px; height: 26px; padding: 0; color: var(--faint); }
  .icon { background: transparent; border: 0; color: var(--muted); padding: 4px 6px; border-radius: 5px; }
  .icon:hover { background: var(--hover2); color: var(--accent); }

  .welcome { display: grid; grid-template-columns: 1fr 1fr; max-width: 820px; margin: clamp(24px, 10vh, 100px) auto 0;
    background: var(--panel); border: 1px solid var(--line); border-radius: 14px; overflow: hidden; }
  .welcome-intro { padding: clamp(20px, 3vw, 40px); background: linear-gradient(140deg, var(--tint), transparent 85%); }
  .welcome-intro img { display: block; margin-bottom: 18px; }
  .welcome h2, .no-hosts h2 { margin: 0; font-size: 24px; letter-spacing: -.035em; }
  .welcome p, .no-hosts p { margin: 8px 0 0; line-height: 1.6; color: var(--muted); }
  .setup-actions { padding: 16px; display: flex; flex-direction: column; justify-content: center; }
  .setup-actions button { background: none; border: 0; border-radius: 8px; color: var(--text); display: grid;
    grid-template-columns: 20px 1fr auto; align-items: center; gap: 12px; padding: 14px 12px; text-align: left; font-weight: 600; }
  .setup-actions button:hover, .setup-actions button:focus-visible { background: var(--tint); }
  .setup-actions button :global(svg) { color: var(--muted); }
  .setup-actions small { display: block; font-size: 12px; color: var(--muted); font-weight: 400; margin-top: 3px; }
  .no-hosts { max-width: 520px; text-align: center; margin: 8vh auto; overflow-wrap: anywhere; }
  .no-hosts > :global(svg) { color: var(--faint); margin-bottom: 12px; }
  .no-hosts h2 { font-size: 18px; }
  .no-hosts button { margin-top: 16px; }
  @media (max-width: 960px) {
    .app { --sidebar-width: 176px; }
    .welcome { margin-top: 20px; }
    .setup-actions { padding: 8px; }
  }
  .toast { position: fixed; bottom: 18px; left: 50%; transform: translateX(-50%); background: var(--panel2);
    border: 1px solid var(--line); padding: 10px 16px; border-radius: 8px; z-index: 20; box-shadow: 0 10px 30px var(--shadow); }
</style>
