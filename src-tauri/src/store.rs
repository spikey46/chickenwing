// ChickenWing - host store (groups + hosts), kept as JSON in the user's config dir.
// SPDX-License-Identifier: GPL-3.0-or-later

use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::fs;
use std::path::PathBuf;

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
#[serde(default)]
pub struct Group {
    pub id: String,
    pub name: String,
    pub color: String,
    /// Parent group id (subgroups); None = top level.
    pub parent: Option<String>,
    /// Saved login used by the group's hosts.
    pub login: Option<String>,
    /// Login defaults inherited by every host of the group that leaves the field empty.
    pub user: String,
    pub port: Option<u16>,
    /// Private key / certificate base path passed as `-i`.
    pub identity: String,
    /// Jump host(s) passed as `-J`.
    pub jump: String,
    /// Put in front of the host's own extra arguments.
    pub extra_args: Vec<String>,
    /// VPN (id in `Store::vpns`) the group's hosts connect through.
    pub vpn: Option<String>,
    /// Comes from ChickenWing Server: read-only here, except the login.
    pub remote: bool,
    /// shared group you may add hosts to
    #[serde(default)]
    pub editable: bool,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
#[serde(default)]
pub struct Host {
    pub id: String,
    /// Display name.
    pub label: String,
    /// What is passed to `ssh`: an alias from ~/.ssh/config, a hostname or an IP.
    pub address: String,
    /// Optional overrides. Empty = let ~/.ssh/config decide.
    pub user: String,
    pub port: Option<u16>,
    pub group: Option<String>,
    pub tags: Vec<String>,
    pub notes: String,
    /// Extra raw ssh arguments, e.g. ["-A"].
    pub extra_args: Vec<String>,
    /// `-i` key path and `-J` jump host; empty = inherit from the group, then ~/.ssh/config.
    pub identity: String,
    pub jump: String,
    /// Saved login (user / key / password) for this host; None = inherit.
    pub login: Option<String>,
    /// VPN (id in `Store::vpns`) this host connects through; None = inherit.
    pub vpn: Option<String>,
    /// Comes from ChickenWing Server: read-only here, except the login.
    pub remote: bool,
    /// Shared host you may change on the server.
    pub editable: bool,
}

/// A command to type into a terminal.
#[derive(Serialize, Deserialize, Clone, Debug, Default)]
#[serde(default)]
pub struct Snippet {
    pub id: String,
    pub name: String,
    pub text: String,
    /// Press Enter after it.
    pub run: bool,
    /// Shared by the server: read only here, and never run by itself.
    pub remote: bool,
}

/// A port forwarding through one of the hosts.
#[derive(Serialize, Deserialize, Clone, Debug, Default)]
#[serde(default)]
pub struct Forward {
    pub id: String,
    pub name: String,
    /// The host's id.
    pub host: String,
    /// "local" (-L), "remote" (-R) or "dynamic" (-D, a SOCKS proxy)
    pub kind: String,
    /// Where it listens; empty = 127.0.0.1.
    pub bind: String,
    pub port: u16,
    pub target_host: String,
    pub target_port: u16,
    /// Shared by the server: read only here.
    pub remote: bool,
}

/// Where the encrypted sync file is. The password and the passphrase are in the OS keyring.
#[derive(Serialize, Deserialize, Clone, Debug, Default)]
#[serde(default)]
pub struct SyncLink {
    /// "webdav" or "git"
    pub kind: String,
    pub url: String,
    pub user: String,
    /// Unix time of the last successful sync; 0 = never.
    pub synced: u64,
}

/// A saved login. The password itself is in the OS keyring under the login id.
#[derive(Serialize, Deserialize, Clone, Debug, Default)]
#[serde(default)]
pub struct Login {
    pub id: String,
    pub name: String,
    pub user: String,
    pub identity: String,
    pub has_password: bool,
}

/// A WireGuard VPN that runs inside the app. What is here is for display; the config itself,
/// with its keys, is in the OS keyring under "wg-<id>".
#[derive(Serialize, Deserialize, Clone, Debug, Default)]
#[serde(default)]
pub struct Vpn {
    pub id: String,
    pub name: String,
    /// host:port of the peer.
    pub endpoint: String,
    /// Our address(es) inside the tunnel.
    pub address: String,
    /// Switched off on this computer: its hosts are connected to directly.
    pub off: bool,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
#[serde(default)]
pub struct Store {
    pub version: u32,
    pub groups: Vec<Group>,
    pub hosts: Vec<Host>,
    pub logins: Vec<Login>,
    pub vpns: Vec<Vpn>,
    pub snippets: Vec<Snippet>,
    pub forwards: Vec<Forward>,
    /// Encrypted sync between your own computers.
    pub sync: Option<SyncLink>,
    /// The ChickenWing Server the `remote` entries come from.
    pub server: Option<ServerLink>,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
#[serde(default)]
pub struct ServerLink {
    pub url: String,
    pub email: String,
    /// Unix time of the last successful sync; 0 = never.
    pub synced: u64,
}

const PALETTE: &[&str] = &[
    "#f2994a", "#56ccf2", "#6fcf97", "#bb6bd9", "#eb5757", "#f2c94c", "#2f80ed", "#27ae60",
    "#9b51e0", "#e0844b", "#2d9cdb", "#219653",
];

pub fn new_id() -> String {
    uuid::Uuid::new_v4().to_string()
}

fn store_path() -> Result<PathBuf, String> {
    let dir = dirs::config_dir()
        .ok_or("no config directory")?
        .join("chickenwing");
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    Ok(dir.join("hosts.json"))
}

pub fn load() -> Result<Store, String> {
    let p = store_path()?;
    if !p.exists() {
        return Ok(Store { version: 2, ..Default::default() });
    }
    let s = fs::read_to_string(&p).map_err(|e| e.to_string())?;
    let mut st: Store = serde_json::from_str(&s).map_err(|e| format!("{}: {e}", p.display()))?;
    if st.version < 2 {
        st.nest_slash_groups();
        st.version = 2;
    }
    Ok(st)
}

pub fn save(store: &Store) -> Result<(), String> {
    let p = store_path()?;
    let tmp = p.with_extension("json.tmp");
    let s = serde_json::to_string_pretty(store).map_err(|e| e.to_string())?;
    fs::write(&tmp, s).map_err(|e| e.to_string())?;
    // keep one backup of the previous file
    if p.exists() {
        let _ = fs::copy(&p, p.with_extension("json.bak"));
    }
    fs::rename(&tmp, &p).map_err(|e| e.to_string())
}

impl Store {
    /// Return the id of the group with this name, creating it if needed.
    /// Group id for a path like "Globex/Site B": every level is a (sub)group, created when missing.
    pub fn group_id(&mut self, path: &str) -> String {
        let mut parent: Option<String> = None;
        for part in path.split(['/', '\\']).map(str::trim).filter(|p| !p.is_empty()) {
            parent = Some(self.child_group(parent.as_deref(), part));
        }
        parent.unwrap_or_else(|| self.child_group(None, path.trim()))
    }

    fn child_group(&mut self, parent: Option<&str>, name: &str) -> String {
        if let Some(g) = self.groups.iter().find(|g| g.name == name && g.parent.as_deref() == parent) {
            return g.id.clone();
        }
        let color = match parent.and_then(|p| self.groups.iter().find(|g| g.id == p)) {
            Some(pg) => pg.color.clone(), // subgroups start with their parent's colour
            None => PALETTE[self.groups.iter().filter(|g| g.parent.is_none()).count() % PALETTE.len()].to_string(),
        };
        let g = Group { id: new_id(), name: name.to_string(), color, parent: parent.map(String::from), ..Default::default() };
        let id = g.id.clone();
        self.groups.push(g);
        id
    }

    /// One-time migration (store v1 -> v2): a flat group named "A/B" becomes subgroup B of A.
    pub fn nest_slash_groups(&mut self) {
        let flat: Vec<(String, String)> = self
            .groups
            .iter()
            .filter(|g| g.parent.is_none() && (g.name.contains('/') || g.name.contains('\\')))
            .map(|g| (g.id.clone(), g.name.clone()))
            .collect();
        for (old_id, name) in flat {
            let mut parts: Vec<String> = name.split(['/', '\\']).map(|p| p.trim().to_string()).filter(|p| !p.is_empty()).collect();
            let Some(last) = parts.pop() else { continue };
            if parts.is_empty() { continue; }
            let parent = self.group_id(&parts.join("/"));
            if let Some(g) = self.groups.iter_mut().find(|g| g.id == old_id) {
                g.name = last;
                g.parent = Some(parent);
            }
        }
    }

    /// Write groups, hosts and logins to a backup file. Passwords stay in the OS keyring.
    pub fn export_backup(&self, path: &str) -> Result<(), String> {
        // shared entries belong to the server: a backup holds only your own
        let mut own = self.clone();
        own.groups.retain(|g| !g.remote);
        own.hosts.retain(|h| !h.remote);
        own.snippets.retain(|s| !s.remote);
        own.forwards.retain(|f| !f.remote);
        own.server = None;
        own.sync = None;
        for v in &mut own.vpns { v.off = false; }
        own.drop_dangling();
        let s = serde_json::to_string_pretty(&own).map_err(|e| e.to_string())?;
        fs::write(path, s).map_err(|e| format!("{path}: {e}"))
    }

    /// Merge a backup written by `export_backup`: logins and groups that are not here yet
    /// (by id) and hosts that are not here yet (by id, then by address + port).
    /// Returns (hosts added, ids of the logins added).
    pub fn import_backup(&mut self, path: &str) -> Result<(usize, Vec<String>), String> {
        let text = fs::read_to_string(path).map_err(|e| format!("{path}: {e}"))?;
        let mut other: Store = serde_json::from_str(&text).map_err(|e| format!("not a ChickenWing backup: {e}"))?;
        if other.version < 2 {
            other.nest_slash_groups();
        }
        for g in &mut other.groups { g.remote = false; }
        for h in &mut other.hosts { h.remote = false; }
        for s in &mut other.snippets { s.remote = false; }
        for f in &mut other.forwards { f.remote = false; }
        let mut new_logins = Vec::new();
        for l in other.logins {
            if l.id.is_empty() || self.logins.iter().any(|x| x.id == l.id) { continue; }
            new_logins.push(l.id.clone());
            self.logins.push(l);
        }
        // a backup carries no keys: such a VPN is listed, and says so when it is used
        for v in other.vpns {
            if !v.id.is_empty() && !self.vpns.iter().any(|x| x.id == v.id) { self.vpns.push(v); }
        }
        for g in other.groups {
            if g.id.is_empty() || self.groups.iter().any(|x| x.id == g.id) { continue; }
            self.groups.push(g);
        }
        for x in other.snippets {
            if !x.id.is_empty() && !self.snippets.iter().any(|s| s.id == x.id) { self.snippets.push(x); }
        }
        let mut ids: HashSet<String> = self.hosts.iter().map(|h| h.id.clone()).collect();
        let mut known = self.known();
        let mut added = 0;
        for mut h in other.hosts {
            if h.address.is_empty() || ids.contains(&h.id) || !known.insert((h.address.to_lowercase(), h.port)) { continue; }
            if h.id.is_empty() { h.id = new_id(); }
            ids.insert(h.id.clone());
            self.hosts.push(h);
            added += 1;
        }
        // of a host that is here under another id, the forwardings are left out
        for f in other.forwards {
            if !f.id.is_empty() && ids.contains(&f.host) && !self.forwards.iter().any(|x| x.id == f.id) { self.forwards.push(f); }
        }
        Ok((added, new_logins))
    }

    /// Forgets parents and groups that no longer exist.
    /// Whether this VPN is switched off here, so that its hosts are connected to directly.
    pub fn vpn_off(&self, id: Option<&str>) -> bool {
        self.vpns.iter().any(|v| v.off && Some(v.id.as_str()) == id)
    }

    pub fn drop_dangling(&mut self) {
        let ids: HashSet<String> = self.groups.iter().map(|g| g.id.clone()).collect();
        for g in &mut self.groups {
            if g.parent.as_ref().is_some_and(|p| !ids.contains(p)) { g.parent = None; }
        }
        let vpns: HashSet<&str> = self.vpns.iter().map(|v| v.id.as_str()).collect();
        for g in &mut self.groups {
            if g.vpn.as_ref().is_some_and(|v| !vpns.contains(v.as_str())) { g.vpn = None; }
        }
        for h in &mut self.hosts {
            if h.group.as_ref().is_some_and(|g| !ids.contains(g)) { h.group = None; }
            if h.vpn.as_ref().is_some_and(|v| !vpns.contains(v.as_str())) { h.vpn = None; }
        }
        let hosts: HashSet<&str> = self.hosts.iter().map(|h| h.id.as_str()).collect();
        self.forwards.retain(|f| hosts.contains(f.host.as_str()));
    }

    /// What the window wants saved, on top of what is on disk: shared entries and the server
    /// link stay as they are on disk; of a shared entry only the picked login and VPN are taken.
    pub fn keep_shared(mut self, disk: &Store) -> Store {
        type Picked<'a> = std::collections::HashMap<&'a str, (&'a Option<String>, &'a Option<String>)>;
        let of_groups: Picked = self.groups.iter().map(|g| (g.id.as_str(), (&g.login, &g.vpn))).collect();
        let of_hosts: Picked = self.hosts.iter().map(|h| (h.id.as_str(), (&h.login, &h.vpn))).collect();
        let groups: Vec<Group> = disk.groups.iter().filter(|g| g.remote).map(|g| {
            let (login, vpn) = of_groups.get(g.id.as_str()).map_or((g.login.clone(), g.vpn.clone()), |(l, v)| ((*l).clone(), (*v).clone()));
            Group { login, vpn, ..g.clone() }
        }).collect();
        let hosts: Vec<Host> = disk.hosts.iter().filter(|h| h.remote).map(|h| {
            let (login, vpn) = of_hosts.get(h.id.as_str()).map_or((h.login.clone(), h.vpn.clone()), |(l, v)| ((*l).clone(), (*v).clone()));
            Host { login, vpn, ..h.clone() }
        }).collect();
        self.groups.retain(|g| !g.remote);
        self.hosts.retain(|h| !h.remote);
        self.groups.extend(groups);
        self.hosts.extend(hosts);
        self.snippets.retain(|s| !s.remote);
        self.snippets.extend(disk.snippets.iter().filter(|s| s.remote).cloned());
        self.forwards.retain(|f| !f.remote);
        self.forwards.extend(disk.forwards.iter().filter(|f| f.remote).cloned());
        self.server = disk.server.clone();
        self.sync = disk.sync.clone();
        self.drop_dangling();
        self
    }

    fn known(&self) -> HashSet<(String, Option<u16>)> {
        self.hosts
            .iter()
            .map(|h| (h.address.to_lowercase(), h.port))
            .collect()
    }

    /// Concrete `Host` entries of an OpenSSH config file, added to the store; `None` = ~/.ssh/config.
    #[cfg(test)]
    pub fn import_ssh_config(&mut self, file: Option<&str>) -> Result<usize, String> {
        Ok(self.add_candidates(parse_ssh_config(file)?))
    }

    /// A CSV host list, added to the store (see [`parse_csv`]).
    #[cfg(test)]
    pub fn import_csv(&mut self, path: &str) -> Result<usize, String> {
        Ok(self.add_candidates(parse_csv(path)?))
    }

    /// Marks the candidates that are already in the store, or earlier in the same list.
    pub fn mark_existing(&self, list: &mut [Candidate]) {
        let mut known = self.known();
        for c in list {
            c.exists = !known.insert((c.address.to_lowercase(), c.port));
        }
    }

    /// Adds the candidates as hosts (groups created as needed); ones already there are skipped.
    pub fn add_candidates(&mut self, list: Vec<Candidate>) -> usize {
        let mut known = self.known();
        let mut added = 0;
        for c in list {
            let address = c.address.trim().to_string();
            if address.is_empty() || !known.insert((address.to_lowercase(), c.port)) {
                continue;
            }
            let path = c.group.trim().replace('\\', "/");
            let group = if path.trim_matches('/').is_empty() { None } else { Some(self.group_id(&path)) };
            let label = c.label.trim().to_string();
            self.hosts.push(Host {
                id: new_id(),
                label: if label.is_empty() { address.clone() } else { label },
                address,
                user: c.user.trim().to_string(),
                port: c.port,
                group,
                tags: c.tags,
                extra_args: c.extra_args,
                ..Default::default()
            });
            added += 1;
        }
        added
    }
}

/// The argv for `ssh` for this host. Overrides only when set; otherwise ~/.ssh/config decides.
/// A host found in an import file, before it is added: what the import preview lists.
#[derive(Serialize, Deserialize, Clone, Debug, Default)]
#[serde(default)]
pub struct Candidate {
    pub label: String,
    pub address: String,
    pub user: String,
    pub port: Option<u16>,
    /// Group path (`A/B` nests); empty = ungrouped.
    pub group: String,
    pub tags: Vec<String>,
    pub extra_args: Vec<String>,
    /// From an ssh config, shown only: its HostName and User (ssh reads them itself).
    pub hostname: String,
    pub config_user: String,
    /// Already in the store, or earlier in the same file.
    pub exists: bool,
}

/// One host per concrete `Host` block of an OpenSSH config file (`None` = ~/.ssh/config):
/// its first name is the alias, further names on the line (often the FQDN) are aliases of the
/// same host. Wildcard-only blocks and `Match` blocks are skipped. Hosts from any other file
/// than ~/.ssh/config connect with `-F <file>`, because their aliases exist only there.
pub fn parse_ssh_config(file: Option<&str>) -> Result<Vec<Candidate>, String> {
    let default = dirs::home_dir().ok_or("no home")?.join(".ssh").join("config");
    let path = file.map(PathBuf::from).unwrap_or_else(|| default.clone());
    let text = fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?;
    let same = match (path.canonicalize(), default.canonicalize()) {
        (Ok(x), Ok(y)) => x == y,
        _ => path == default,
    };
    let (group, extra_args) = if same {
        ("SSH config".to_string(), Vec::new())
    } else {
        let abs = path.canonicalize().unwrap_or(path.clone());
        let name = abs.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        (format!("SSH config {name}"), vec!["-F".to_string(), abs.to_string_lossy().into_owned()])
    };
    let mut out: Vec<Candidate> = Vec::new();
    let mut cur: Option<usize> = None;
    for line in text.lines() {
        let t = line.trim();
        if t.is_empty() || t.starts_with('#') {
            continue;
        }
        let mut parts = t.splitn(2, |c: char| c.is_whitespace() || c == '=');
        let key = parts.next().unwrap_or("");
        let val = parts.next().unwrap_or("").trim().trim_start_matches('=').trim();
        if key.eq_ignore_ascii_case("host") {
            cur = val.split_whitespace().find(|n| !n.contains(['*', '?', '!'])).map(|n| {
                out.push(Candidate {
                    label: n.to_string(),
                    address: n.to_string(),
                    group: group.clone(),
                    extra_args: extra_args.clone(),
                    ..Default::default()
                });
                out.len() - 1
            });
        } else if key.eq_ignore_ascii_case("match") {
            cur = None;
        } else if let Some(i) = cur {
            let v = val.trim_matches('"').to_string();
            if key.eq_ignore_ascii_case("hostname") && out[i].hostname.is_empty() {
                out[i].hostname = v;
            } else if key.eq_ignore_ascii_case("user") && out[i].config_user.is_empty() {
                out[i].config_user = v;
            }
        }
    }
    Ok(out)
}

/// A host list as CSV with a header row; only an address column is required.
/// Columns are matched by name, case ignored, in any order (a Termius export fits as is):
/// address = Hostname/IP, Hostname, Host, Address, IP · label = Label, Name, Alias ·
/// group = Groups, Group, Folder (`A/B` or `A\B` nests) · Port · User, Username, Login · Tags.
/// Separator `,` or `;` (as spreadsheets save it), whichever the header row uses more.
pub fn parse_csv(path: &str) -> Result<Vec<Candidate>, String> {
    let text = fs::read_to_string(path).map_err(|e| format!("{path}: {e}"))?;
    let text = text.trim_start_matches('\u{feff}');
    let first = text.lines().next().unwrap_or("");
    let sep = if first.matches(';').count() > first.matches(',').count() { b';' } else { b',' };
    let mut rdr = csv::ReaderBuilder::new().flexible(true).delimiter(sep).from_reader(text.as_bytes());
    let headers = rdr.headers().map_err(|e| e.to_string())?.clone();
    let col = |names: &[&str]| names.iter().find_map(|n| headers.iter().position(|h| h.trim().eq_ignore_ascii_case(n)));
    let (c_group, c_label, c_tags, c_host, c_port, c_user) = (
        col(&["Groups", "Group", "Folder"]),
        col(&["Label", "Name", "Alias"]),
        col(&["Tags", "Tag"]),
        col(&["Hostname/IP", "Hostname", "Host", "Address", "IP"])
            .ok_or("the CSV needs an address column: Hostname, Host, Address or IP")?,
        col(&["Port"]),
        col(&["User", "Username", "Login"]),
    );
    let mut out = Vec::new();
    for rec in rdr.records() {
        let rec = rec.map_err(|e| e.to_string())?;
        let get = |c: Option<usize>| c.and_then(|i| rec.get(i)).unwrap_or("").trim().to_string();
        let address = get(Some(c_host));
        if address.is_empty() {
            continue;
        }
        let label = get(c_label);
        out.push(Candidate {
            label: if label.is_empty() { address.clone() } else { label },
            port: get(c_port).parse::<u16>().ok().filter(|p| *p != 22),
            user: get(c_user),
            group: get(c_group).replace('\\', "/"),
            tags: get(c_tags).split([',', ';']).map(|t| t.trim().to_string()).filter(|t| !t.is_empty()).collect(),
            address,
            ..Default::default()
        });
    }
    Ok(out)
}

pub fn ssh_args(h: &Host) -> Vec<String> {
    let mut a = Vec::new();
    if let Some(p) = h.port {
        a.push("-p".into());
        a.push(p.to_string());
    }
    if !h.user.is_empty() {
        a.push("-l".into());
        a.push(h.user.clone());
    }
    if !h.identity.is_empty() {
        a.push("-i".into());
        a.push(h.identity.clone());
    }
    if !h.jump.is_empty() {
        a.push("-J".into());
        a.push(h.jump.clone());
    }
    a.extend(h.extra_args.iter().cloned());
    a.push(h.address.clone());
    a
}

/// The host as it will be connected: empty fields filled from its group.
/// Walks host -> its group -> parent groups; at every level the field itself wins over
/// that level's saved login, and the nearest level that sets a value wins overall.
/// Extra arguments add up, outermost group first.
/// Returns the connectable host and the id of the login whose password may be typed in.
pub fn resolve_full(h: &Host, groups: &[Group], logins: &[Login]) -> (Host, Option<String>) {
    let mut r = h.clone();
    let mut chain: Vec<&Group> = Vec::new();
    let mut cur = h.group.clone();
    while let Some(id) = cur {
        let Some(g) = groups.iter().find(|g| g.id == id) else { break };
        if chain.iter().any(|x| x.id == g.id) { break; } // cycle guard
        chain.push(g);
        cur = g.parent.clone();
    }
    let login = |id: &Option<String>| id.as_ref().and_then(|id| logins.iter().find(|l| &l.id == id));
    // (user, port, identity, jump, login) per level, host first
    let mut levels = vec![(h.user.clone(), h.port, h.identity.clone(), h.jump.clone(), login(&h.login))];
    for g in &chain {
        levels.push((g.user.clone(), g.port, g.identity.clone(), g.jump.clone(), login(&g.login)));
    }
    let pick = |own: fn(&(String, Option<u16>, String, String, Option<&Login>)) -> String,
                from_login: fn(&Login) -> String| {
        levels.iter().find_map(|l| {
            let v = own(l);
            if !v.is_empty() { return Some(v); }
            l.4.map(from_login).filter(|v| !v.is_empty())
        }).unwrap_or_default()
    };
    r.user = pick(|l| l.0.clone(), |x| x.user.clone());
    r.identity = pick(|l| l.2.clone(), |x| x.identity.clone());
    r.port = levels.iter().find_map(|l| l.1);
    r.jump = levels.iter().map(|l| l.3.clone()).find(|v| !v.is_empty()).unwrap_or_default();
    r.vpn = h.vpn.clone().or_else(|| chain.iter().find_map(|g| g.vpn.clone()));
    r.extra_args = chain.iter().rev().flat_map(|g| g.extra_args.iter().cloned()).chain(h.extra_args.iter().cloned()).collect();
    let pw = levels.iter().find_map(|l| l.4).filter(|l| l.has_password).map(|l| l.id.clone());
    if pw.is_some() {
        // ssh tries every agent key first and the server drops us at MaxAuthTries
        // ("Too many authentication failures") before the password prompt.
        let o = if r.identity.is_empty() {
            vec!["-o", "PubkeyAuthentication=no", "-o", "PreferredAuthentications=keyboard-interactive,password"]
        } else {
            vec!["-o", "IdentitiesOnly=yes"]
        };
        let mut extra: Vec<String> = o.into_iter().map(String::from).collect();
        extra.append(&mut r.extra_args);
        r.extra_args = extra;
    }
    (r, pw)
}

#[cfg(test)]
pub fn resolve(h: &Host, groups: &[Group]) -> Host {
    resolve_full(h, groups, &[]).0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn saved_login_fills_user_key_and_password() {
        let lg = Login { id: "L".into(), name: "pve".into(), user: "root".into(), identity: "~/.ssh/k".into(), has_password: true };
        let g = Group { id: "g".into(), login: Some("L".into()), port: Some(2200), ..Default::default() };
        let h = Host { address: "pve5".into(), group: Some("g".into()), ..Default::default() };
        let (r, pw) = resolve_full(&h, &[g.clone()], &[lg.clone()]);
        assert_eq!(ssh_args(&r), vec!["-p", "2200", "-l", "root", "-i", "~/.ssh/k", "-o", "IdentitiesOnly=yes", "pve5"]);
        // password only: no agent keys, straight to the password prompt
        let lg2 = Login { identity: String::new(), ..lg.clone() };
        let a = ssh_args(&resolve_full(&h, &[g.clone()], &[lg2]).0);
        assert!(a.windows(2).any(|w| w[1] == "PubkeyAuthentication=no"));
        assert_eq!(pw.as_deref(), Some("L"));
        // the host's own user beats the group's login
        let h2 = Host { user: "alice".into(), ..h };
        assert_eq!(resolve_full(&h2, &[g], &[lg]).0.user, "alice");
    }

    #[test]
    fn subgroups_inherit_and_slash_names_nest() {
        let mut st = Store::default();
        let lon = st.group_id("Acme/London");
        let ptv = st.groups.iter().find(|g| g.name == "Acme").unwrap().id.clone();
        assert_eq!(st.groups.iter().find(|g| g.id == lon).unwrap().parent.as_deref(), Some(ptv.as_str()));
        assert_eq!(st.group_id("Acme\\London"), lon); // same path, same group
        st.groups.iter_mut().find(|g| g.id == ptv).unwrap().user = "root".into();
        st.groups.iter_mut().find(|g| g.id == lon).unwrap().jump = "bastion".into();
        let h = Host { address: "front-1".into(), group: Some(lon.clone()), ..Default::default() };
        assert_eq!(ssh_args(&resolve(&h, &st.groups)), vec!["-l", "root", "-J", "bastion", "front-1"]);

        let mut old = Store { groups: vec![Group { id: "x".into(), name: "Globex/Site B".into(), ..Default::default() }], ..Default::default() };
        old.nest_slash_groups();
        let mz = old.groups.iter().find(|g| g.id == "x").unwrap();
        assert_eq!(mz.name, "Site B");
        assert_eq!(old.groups.iter().find(|g| Some(&g.id) == mz.parent.as_ref()).unwrap().name, "Globex");
    }

    #[test]
    fn host_inherits_empty_fields_from_group() {
        let g = Group {
            id: "g".into(), user: "almalinux".into(), port: Some(2222), identity: "~/.ssh/id_ed25519".into(),
            jump: "bastion".into(), extra_args: vec!["-A".into()], ..Default::default()
        };
        let h = Host { address: "t1".into(), group: Some("g".into()), user: "root".into(), extra_args: vec!["-v".into()], ..Default::default() };
        let r = resolve(&h, &[g]);
        assert_eq!(ssh_args(&r), vec!["-p", "2222", "-l", "root", "-i", "~/.ssh/id_ed25519", "-J", "bastion", "-A", "-v", "t1"]);
        let lone = Host { address: "x".into(), group: Some("missing".into()), ..Default::default() };
        assert_eq!(ssh_args(&resolve(&lone, &[])), vec!["x"]);
    }

    #[test]
    fn csv_import_takes_other_column_names_and_semicolons() {
        let p = std::env::temp_dir().join(format!("cw-{}.csv", new_id()));
        std::fs::write(&p, "\u{feff}Name;Address;User;Port;Folder\nweb;10.0.0.5;root;2222;Office/Rack\n;db.lan;;;\n").unwrap();
        let mut s = Store::default();
        assert_eq!(s.import_csv(p.to_str().unwrap()).unwrap(), 2);
        let web = &s.hosts[0];
        assert_eq!((web.label.as_str(), web.address.as_str(), web.user.as_str(), web.port), ("web", "10.0.0.5", "root", Some(2222)));
        assert_eq!(s.groups.iter().find(|g| Some(&g.id) == web.group.as_ref()).unwrap().name, "Rack");
        assert_eq!((s.hosts[1].label.as_str(), s.hosts[1].group.is_none()), ("db.lan", true));
        std::fs::remove_file(&p).unwrap();
    }

    #[test]
    fn saving_cannot_change_shared_entries_except_the_login() {
        let mut disk = Store { version: 2, ..Default::default() };
        disk.hosts.push(Host { id: "srv-h1".into(), address: "shared".into(), remote: true, ..Default::default() });
        let mut ui = disk.clone();
        ui.hosts[0].address = "changed".into();
        ui.hosts[0].login = Some("L".into());
        ui.hosts.push(Host { id: "fake".into(), address: "x".into(), remote: true, ..Default::default() });
        ui.hosts.push(Host { id: "mine".into(), address: "local".into(), ..Default::default() });
        let out = ui.keep_shared(&disk);
        let s1 = out.hosts.iter().find(|h| h.id == "srv-h1").unwrap();
        assert_eq!((s1.address.as_str(), s1.login.as_deref()), ("shared", Some("L")));
        assert_eq!(out.hosts.len(), 2);
        let mut emptied = out.clone();
        emptied.hosts.clear();
        assert_eq!(emptied.keep_shared(&out).hosts.len(), 1); // a delete in the window does not remove it
    }

    #[test]
    fn vpn_comes_from_the_nearest_level_and_a_deleted_one_is_unpicked() {
        let mut s = Store { vpns: vec![Vpn { id: "office".into(), ..Default::default() }, Vpn { id: "lab".into(), ..Default::default() }], ..Default::default() };
        s.groups.push(Group { id: "top".into(), vpn: Some("office".into()), ..Default::default() });
        s.groups.push(Group { id: "sub".into(), parent: Some("top".into()), ..Default::default() });
        s.hosts.push(Host { id: "a".into(), group: Some("sub".into()), ..Default::default() });
        s.hosts.push(Host { id: "b".into(), group: Some("sub".into()), vpn: Some("lab".into()), ..Default::default() });
        s.hosts.push(Host { id: "c".into(), ..Default::default() });
        let vpn = |s: &Store, i: usize| resolve_full(&s.hosts[i], &s.groups, &s.logins).0.vpn;
        assert_eq!((vpn(&s, 0).as_deref(), vpn(&s, 1).as_deref(), vpn(&s, 2)), (Some("office"), Some("lab"), None));
        s.vpns[0].off = true;
        assert!(s.vpn_off(Some("office")) && !s.vpn_off(Some("lab")) && !s.vpn_off(None));
        s.vpns.remove(0);
        s.drop_dangling();
        assert_eq!((vpn(&s, 0), vpn(&s, 1).as_deref()), (None, Some("lab")));
    }

    #[test]
    fn ssh_config_from_another_file_connects_with_dash_f() {
        let dir = std::env::temp_dir().join(format!("cw-sshcfg-{}", new_id()));
        std::fs::create_dir_all(&dir).unwrap();
        let p = dir.join("work_config");
        std::fs::write(&p, "Host *\n  User x\nHost alpha alpha.example.org\n  HostName alpha.example.org\n  User = bob\nHost !neg gamma\nMatch host x\n  User nobody\n").unwrap();
        let c = parse_ssh_config(Some(p.to_str().unwrap())).unwrap();
        assert_eq!(c.len(), 2); // one per block: the FQDN is an alias of alpha, not a second host
        assert_eq!((c[0].hostname.as_str(), c[0].config_user.as_str()), ("alpha.example.org", "bob"));
        assert_eq!((c[1].address.as_str(), c[1].config_user.as_str()), ("gamma", ""));
        let mut s = Store::default();
        assert_eq!(s.import_ssh_config(Some(p.to_str().unwrap())).unwrap(), 2);
        let abs = p.canonicalize().unwrap().to_string_lossy().into_owned();
        assert_eq!(ssh_args(&s.hosts[0]), vec!["-F".to_string(), abs, "alpha".into()]);
        assert_eq!(s.groups[0].name, "SSH config work_config");
        let mut again = parse_ssh_config(Some(p.to_str().unwrap())).unwrap();
        s.mark_existing(&mut again);
        assert!(again.iter().all(|c| c.exists));
        assert_eq!(s.import_ssh_config(Some(p.to_str().unwrap())).unwrap(), 0); // already there
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn ssh_args_only_overrides_what_is_set() {
        let mut h = Host { address: "web-01".into(), ..Default::default() };
        assert_eq!(ssh_args(&h), vec!["web-01"]);
        h.port = Some(2222);
        h.user = "root".into();
        h.extra_args = vec!["-J".into(), "bastion".into()];
        assert_eq!(ssh_args(&h), vec!["-p", "2222", "-l", "root", "-J", "bastion", "web-01"]);
    }

    #[test]
    fn backup_round_trip_merges_without_duplicates() {
        let dir = std::env::temp_dir().join(format!("cw-test-{}", new_id()));
        std::fs::create_dir_all(&dir).unwrap();
        let p = dir.join("backup.json");
        let mut a = Store { version: 2, ..Default::default() };
        let g = a.group_id("TV/London");
        a.logins.push(Login { id: "L".into(), name: "root".into(), user: "root".into(), has_password: true, ..Default::default() });
        a.hosts.push(Host { id: "h1".into(), label: "front".into(), address: "10.0.0.1".into(), group: Some(g.clone()), login: Some("L".into()), ..Default::default() });
        a.hosts.push(Host { id: "h2".into(), label: "back".into(), address: "10.0.0.2".into(), ..Default::default() });
        a.export_backup(p.to_str().unwrap()).unwrap();

        // the other machine already has 10.0.0.2 under another id
        let mut b = Store { version: 2, ..Default::default() };
        b.hosts.push(Host { id: "mine".into(), address: "10.0.0.2".into(), ..Default::default() });
        let (n, logins) = b.import_backup(p.to_str().unwrap()).unwrap();
        assert_eq!((n, logins), (1, vec!["L".to_string()]));
        assert_eq!(b.groups.len(), 2);
        let h = b.hosts.iter().find(|h| h.id == "h1").unwrap();
        assert_eq!((h.group.as_ref(), h.login.as_deref()), (Some(&g), Some("L")));
        // again: nothing new
        assert_eq!(b.import_backup(p.to_str().unwrap()).unwrap(), (0, Vec::<String>::new()));
        assert!(b.import_backup(dir.join("missing.json").to_str().unwrap()).is_err());
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn csv_import_groups_and_dedup() {
        let dir = std::env::temp_dir().join(format!("cw-test-{}", new_id()));
        std::fs::create_dir_all(&dir).unwrap();
        let p = dir.join("t.csv");
        std::fs::write(&p, "Groups,Label,Tags,Hostname/IP,Protocol,Port\nLondon,front-1,front,10.0.0.10,22,22\nCorp\\Lab,ingest,\"a, b\",10.0.0.11,22,2222\nLondon,dup,,10.0.0.10,22,22\n").unwrap();
        let mut s = Store::default();
        assert_eq!(s.import_csv(p.to_str().unwrap()).unwrap(), 2);
        assert_eq!(s.groups.len(), 3); // London, Corp, Corp > Lab
        assert_eq!(s.groups[2].name, "Lab");
        assert_eq!(s.groups[2].parent.as_ref(), Some(&s.groups[1].id));
        assert_eq!(s.hosts[1].port, Some(2222));
        assert_eq!(s.hosts[1].tags, vec!["a", "b"]);
        assert_eq!(s.hosts[0].port, None);
        // importing again adds nothing
        assert_eq!(s.import_csv(p.to_str().unwrap()).unwrap(), 0);
        std::fs::remove_dir_all(dir).ok();
    }
}
