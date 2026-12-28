// ChickenWing - typed bridge to the Rust backend.
// SPDX-License-Identifier: GPL-3.0-or-later
import { invoke } from "@tauri-apps/api/core";

export interface ServerLink {
  url: string;
  email: string;
  /** Unix time of the last successful sync; 0 = never. */
  synced: number;
}

export interface Synced {
  store: Store;
  hosts: number;
  /** Entries left out because their values are not safe. */
  refused: number;
}

export interface Group {
  /** From ChickenWing Server: read-only, except the login. */
  remote?: boolean; editable?: boolean;
  id: string;
  name: string;
  color: string;
  /** Parent group id (subgroup); null = top level. */
  parent: string | null;
  /** Saved login used by the group's hosts. */
  login: string | null;
  /** Login defaults inherited by hosts that leave the field empty. */
  user: string;
  port: number | null;
  identity: string;
  jump: string;
  extra_args: string[];
  /** VPN the group's hosts connect through. */
  vpn: string | null;
}

/** A host found in an import file, before it is added. */
export interface Candidate {
  label: string;
  address: string;
  user: string;
  port: number | null;
  /** Group path, "A/B" nests; empty = ungrouped. */
  group: string;
  tags: string[];
  extra_args: string[];
  /** From an ssh config, shown only. */
  hostname: string;
  config_user: string;
  /** Already in the list (or earlier in the same file). */
  exists: boolean;
}

export interface Host {
  /** From ChickenWing Server: read-only, except the login. `editable` = you may change it there. */
  remote?: boolean; editable?: boolean;
  id: string;
  label: string;
  address: string;
  user: string;
  port: number | null;
  group: string | null;
  tags: string[];
  notes: string;
  extra_args: string[];
  identity: string;
  jump: string;
  login: string | null;
  /** VPN this host connects through; null = from its group. */
  vpn: string | null;
}

/** A WireGuard VPN that runs inside the app; its keys are in the OS keyring, never here. */
export interface Vpn {
  id: string;
  name: string;
  endpoint: string;
  address: string;
  /** Switched off on this computer: its hosts are connected to directly. */
  off?: boolean;
}

/** A saved login; the password is in the OS keyring, never here. */
export interface Login {
  id: string;
  name: string;
  user: string;
  identity: string;
  has_password: boolean;
}

/** A VPN that is running now; one that is not running has no status. */
export interface VpnStatus {
  id: string;
  /** The peer has answered; false = still trying. */
  connected: boolean;
  sessions: number;
  /** Bytes received and sent. */
  rx: number;
  tx: number;
}

/** A command to type into a terminal. */
export interface Snippet {
  id: string;
  name: string;
  text: string;
  /** Press Enter after it. */
  run: boolean;
  /** Shared by the server: read only here. */
  remote?: boolean;
}

/** A port forwarding through one of the hosts. */
export interface Forward {
  id: string;
  name: string;
  /** The host's id. */
  host: string;
  kind: "local" | "remote" | "dynamic";
  /** Where it listens; empty = 127.0.0.1. */
  bind: string;
  port: number;
  target_host: string;
  target_port: number;
  /** Shared by the server: read only here. */
  remote?: boolean;
}

/** A forwarding that runs, or that ended with an error; a stopped one has no status. */
export interface ForwardStatus {
  id: string;
  state: "starting" | "on" | "failed";
  error: string;
}

/** Where the encrypted sync file is. */
export interface SyncLink {
  kind: "webdav" | "git";
  url: string;
  user: string;
  synced: number;
}

export interface Merged {
  store: Store;
  /** Something came from another computer. */
  changed: boolean;
  /** Entries changed on both sides; this computer's version was kept. */
  conflicts: number;
  push: boolean;
}

/** A question of a background ssh or git. */
export interface Ask {
  id: string;
  title: string;
  prompt: string;
  /** "confirm" = yes or no */
  hint: string;
}

export interface FileEntry {
  name: string;
  kind: "dir" | "file" | "link" | "other";
  /** Can be opened as a folder. */
  dir: boolean;
  size: number;
  /** Unix time. */
  mtime: number;
  mode: number;
}

export interface Store {
  server?: ServerLink | null;
  sync?: SyncLink | null;
  version: number;
  groups: Group[];
  hosts: Host[];
  logins: Login[];
  vpns: Vpn[];
  snippets: Snippet[];
  forwards: Forward[];
}

export const api = {
  load: () => invoke<Store>("load_store"),
  save: (store: Store) => invoke<Store>("save_store", { store }),
  serverConnect: (url: string, email: string, password: string, code: string) => invoke<Synced>("server_connect", { url, email, password, code }),
  serverSync: () => invoke<Synced>("server_sync"),
  serverAddHost: (host: Host, newGroup: string) => invoke<Synced>("server_add_host", { host, newGroup }),
  serverUpdateHost: (host: Host) => invoke<Synced>("server_update_host", { host }),
  serverDeleteHost: (id: string) => invoke<Synced>("server_delete_host", { id }),
  serverDisconnect: () => invoke<Store>("server_disconnect"),
  /** Hosts found in a file, nothing saved yet. ssh: no path = ~/.ssh/config; csv: any host list (a Termius export too). */
  previewImport: (kind: "ssh" | "csv", path?: string) => invoke<Candidate[]>("preview_import", { kind, path: path ?? null }),
  /** Adds the hosts picked in the preview. */
  applyImport: (hosts: Candidate[]) => invoke<[Store, number]>("apply_import", { hosts }),
  /** Writes groups, hosts and logins (no passwords) to a file; returns [hosts, logins]. */
  exportBackup: (path: string) => invoke<[number, number]>("export_backup", { path }),
  /** Merges a backup file; returns [store, hosts added, logins added]. */
  importBackup: (path: string) => invoke<[Store, number, number]>("import_backup", { path }),
  /** Writes ~/.ssh/chickenwing.conf and includes it from ~/.ssh/config. */
  exportSshConfig: () => invoke<{ hosts: number; skipped: string[]; path: string }>("export_ssh_config"),
  answerAsk: (id: string, answer: string | null) => invoke<void>("answer_ask", { id, answer }),
  /** Returns the id of the connection and the home folder. */
  sftpOpen: (host: Host, groups: Group[], logins: Login[]) => invoke<[string, string]>("sftp_open", { host, groups, logins }),
  sftpClose: (id: string) => invoke<void>("sftp_close", { id }),
  sftpList: (id: string, path: string) => invoke<[string, FileEntry[]]>("sftp_list", { id, path }),
  sftpMkdir: (id: string, path: string) => invoke<void>("sftp_mkdir", { id, path }),
  sftpRename: (id: string, from: string, to: string) => invoke<void>("sftp_rename", { id, from, to }),
  sftpDelete: (id: string, paths: string[]) => invoke<void>("sftp_delete", { id, paths }),
  /** Returns the number of files, and what was left out. */
  sftpTransfer: (id: string, transfer: string, upload: boolean, paths: string[], to: string) =>
    invoke<[number, string[]]>("sftp_transfer", { id, transfer, upload, paths, to }),
  sftpCancel: (transfer: string) => invoke<void>("sftp_cancel", { transfer }),
  forwardStart: (forward: Forward, host: Host, groups: Group[], logins: Login[]) => invoke<void>("forward_start", { forward, host, groups, logins }),
  forwardStop: (id: string) => invoke<void>("forward_stop", { id }),
  forwardStatus: () => invoke<ForwardStatus[]>("forward_status"),
  /** Returns the store, and whether another computer has synced there before. */
  syncSetup: (kind: string, url: string, user: string, password: string, passphrase: string) =>
    invoke<[Store, boolean]>("sync_setup", { kind, url, user, password, passphrase }),
  syncOff: () => invoke<Store>("sync_off"),
  syncFetch: (interactive: boolean) => invoke<void>("sync_fetch", { interactive }),
  syncMerge: (store: Store) => invoke<Merged>("sync_merge", { store }),
  /** Returns the time of the sync, or null when another computer was faster. */
  syncPush: (interactive: boolean, push: boolean) => invoke<number | null>("sync_push", { interactive, push }),
  sshCommand: (host: Host, groups: Group[], logins: Login[]) => invoke<string>("ssh_command", { host, groups, logins }),
  openSsh: (host: Host, groups: Group[], logins: Login[], cols: number, rows: number) =>
    invoke<string>("open_ssh", { host, groups, logins, cols, rows }),
  /** Adds a VPN from a WireGuard config file; returns the store with it. */
  wgImport: (path: string) => invoke<Store>("wg_import", { path }),
  wgDelete: (id: string) => invoke<Store>("wg_delete", { id }),
  wgStatus: () => invoke<VpnStatus[]>("wg_status"),
  /** Closes the VPN's tunnel, and with it the sessions that go through it. */
  wgDisconnect: (id: string) => invoke<void>("wg_disconnect", { id }),
  setPassword: (id: string, password: string) => invoke<void>("set_login_password", { id, password }),
  deletePassword: (id: string) => invoke<void>("delete_login_password", { id }),
  openLocal: (cols: number, rows: number) => invoke<string>("open_local", { cols, rows }),
  write: (id: string, data: string) => invoke<void>("pty_write", { id, data }),
  resize: (id: string, cols: number, rows: number) => invoke<void>("pty_resize", { id, cols, rows }),
  kill: (id: string) => invoke<void>("pty_kill", { id }),
};

export function newHost(group: string | null = null): Host {
  return {
    id: crypto.randomUUID(),
    label: "",
    address: "",
    user: "",
    port: null,
    group,
    tags: [],
    notes: "",
    extra_args: [],
    identity: "",
    jump: "",
    login: null,
    vpn: null,
  };
}

export function newLogin(): Login {
  return { id: crypto.randomUUID(), name: "", user: "", identity: "", has_password: false };
}

export function newGroup(name: string, color: string, parent: string | null = null): Group {
  return { id: crypto.randomUUID(), name, color, parent, login: null, user: "", port: null, identity: "", jump: "", extra_args: [], vpn: null };
}

/** The group and its parents, nearest first (cycle-safe). */
export function groupChain(id: string | null, groups: Group[]): Group[] {
  const out: Group[] = [];
  let cur = id;
  while (cur) {
    const g = groups.find((x) => x.id === cur);
    if (!g || out.includes(g)) break;
    out.push(g);
    cur = g.parent;
  }
  return out;
}
/** "Acme › London" */
export const groupPath = (id: string | null, groups: Group[]) =>
  groupChain(id, groups).reverse().map((g) => g.name).join(" › ");
/** The group itself plus every subgroup below it. */
export function subtree(id: string, groups: Group[]): Set<string> {
  const out = new Set([id]);
  let grew = true;
  while (grew) {
    grew = false;
    for (const g of groups) if (g.parent && out.has(g.parent) && !out.has(g.id)) { out.add(g.id); grew = true; }
  }
  return out;
}
/** Groups in tree order (parents before children), with their depth. */
export function groupTree(groups: Group[]): { g: Group; depth: number }[] {
  const ids = new Set(groups.map((g) => g.id));
  const kids = (p: string | null) => groups.filter((g) => (g.parent && ids.has(g.parent) ? g.parent : null) === p);
  const out: { g: Group; depth: number }[] = [];
  const walk = (p: string | null, d: number) => { for (const g of kids(p)) { if (out.some((x) => x.g.id === g.id)) continue; out.push({ g, depth: d }); walk(g.id, d + 1); } };
  walk(null, 0);
  return out;
}

/** Same rule as the backend's resolve(): empty host fields come from the group. For display. */
export function effective(h: Host, groups: Group[], logins: Login[] = []): Host {
  const chain = groupChain(h.group, groups);
  const lg = (id: string | null) => (id ? logins.find((l) => l.id === id) : undefined);
  const levels = [
    { user: h.user, port: h.port, identity: h.identity, jump: h.jump, login: lg(h.login) },
    ...chain.map((g) => ({ user: g.user ?? "", port: g.port ?? null, identity: g.identity ?? "", jump: g.jump ?? "", login: lg(g.login) })),
  ];
  const pick = (f: "user" | "identity") => {
    for (const l of levels) { if (l[f]) return l[f]; if (l.login?.[f]) return l.login[f]; }
    return "";
  };
  return {
    ...h,
    user: pick("user"),
    identity: pick("identity"),
    port: levels.find((l) => l.port != null)?.port ?? null,
    jump: levels.find((l) => l.jump)?.jump ?? "",
    extra_args: [...[...chain].reverse().flatMap((g) => g.extra_args ?? []), ...h.extra_args],
  };
}
/** The nearest saved login of a host (own, then its groups). */
export function loginOf(h: { login: string | null; group: string | null }, groups: Group[], logins: Login[]): { login?: Login; inherited: boolean } {
  if (h.login) return { login: logins.find((l) => l.id === h.login), inherited: false };
  for (const g of groupChain(h.group, groups)) if (g.login) return { login: logins.find((l) => l.id === g.login), inherited: true };
  return { inherited: false };
}

/** The nearest VPN of a host (own, then its groups). */
export function vpnOf(h: { vpn: string | null; group: string | null }, groups: Group[], vpns: Vpn[]): Vpn | undefined {
  const id = h.vpn ?? groupChain(h.group, groups).find((g) => g.vpn)?.vpn;
  return id ? vpns.find((v) => v.id === id) : undefined;
}

/** Short user@host:port line for a card. Empty user/port = decided by ~/.ssh/config. */
export function target(h: Host): string {
  const u = h.user ? `${h.user}@` : "";
  const p = h.port ? `:${h.port}` : "";
  return `${u}${h.address}${p}`;
}
