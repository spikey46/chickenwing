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

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
#[serde(default)]
pub struct Store {
    pub version: u32,
    pub groups: Vec<Group>,
    pub hosts: Vec<Host>,
    pub logins: Vec<Login>,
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
        let s = serde_json::to_string_pretty(self).map_err(|e| e.to_string())?;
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
        let mut new_logins = Vec::new();
        for l in other.logins {
            if l.id.is_empty() || self.logins.iter().any(|x| x.id == l.id) { continue; }
            new_logins.push(l.id.clone());
            self.logins.push(l);
        }
        for g in other.groups {
            if g.id.is_empty() || self.groups.iter().any(|x| x.id == g.id) { continue; }
            self.groups.push(g);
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
        Ok((added, new_logins))
    }

    fn known(&self) -> HashSet<(String, Option<u16>)> {
        self.hosts
            .iter()
            .map(|h| (h.address.to_lowercase(), h.port))
            .collect()
    }

    /// Concrete `Host` entries from an OpenSSH config file (wildcards and negations skipped);
    /// `None` = ~/.ssh/config. Hosts from any other file connect with `-F <file>`, because
    /// their aliases exist only there.
    pub fn import_ssh_config(&mut self, file: Option<&str>) -> Result<usize, String> {
        let default = dirs::home_dir().ok_or("no home")?.join(".ssh").join("config");
        let path = file.map(std::path::PathBuf::from).unwrap_or_else(|| default.clone());
        let text = fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?;
        let same = |a: &std::path::Path, b: &std::path::Path| match (a.canonicalize(), b.canonicalize()) {
            (Ok(x), Ok(y)) => x == y,
            _ => a == b,
        };
        let (group_name, extra_args) = if same(&path, &default) {
            ("SSH config".to_string(), Vec::new())
        } else {
            let abs = path.canonicalize().unwrap_or(path.clone());
            let name = abs.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            (format!("SSH config {name}"), vec!["-F".to_string(), abs.to_string_lossy().into_owned()])
        };
        let mut known = self.known();
        let mut added = 0;
        let mut gid: Option<String> = None;
        for line in text.lines() {
            let t = line.trim();
            let mut parts = t.splitn(2, |c: char| c.is_whitespace() || c == '=');
            let key = parts.next().unwrap_or("");
            if !key.eq_ignore_ascii_case("host") {
                continue;
            }
            for name in parts.next().unwrap_or("").split_whitespace() {
                if name.contains(['*', '?', '!']) {
                    continue;
                }
                if !known.insert((name.to_lowercase(), None)) {
                    continue;
                }
                let g = gid.get_or_insert_with(|| self.group_id(&group_name)).clone();
                self.hosts.push(Host {
                    id: new_id(),
                    label: name.to_string(),
                    address: name.to_string(),
                    group: Some(g),
                    extra_args: extra_args.clone(),
                    ..Default::default()
                });
                added += 1;
            }
        }
        Ok(added)
    }

    /// A host list as CSV with a header row; only an address column is required.
    /// Columns are matched by name, case ignored, in any order (a Termius export fits as is):
    /// address = Hostname/IP, Hostname, Host, Address, IP · label = Label, Name, Alias ·
    /// group = Groups, Group, Folder (`A/B` or `A\B` nests) · Port · User, Username, Login · Tags.
    /// Separator `,` or `;` (as spreadsheets save it), whichever the header row uses more.
    pub fn import_csv(&mut self, path: &str) -> Result<usize, String> {
        let text = fs::read_to_string(path).map_err(|e| format!("{path}: {e}"))?;
        let text = text.trim_start_matches('\u{feff}');
        let first = text.lines().next().unwrap_or("");
        let sep = if first.matches(';').count() > first.matches(',').count() { b';' } else { b',' };
        let mut rdr = csv::ReaderBuilder::new()
            .flexible(true)
            .delimiter(sep)
            .from_reader(text.as_bytes());
        let headers = rdr.headers().map_err(|e| e.to_string())?.clone();
        let col = |names: &[&str]| {
            names.iter().find_map(|n| headers.iter().position(|h| h.trim().eq_ignore_ascii_case(n)))
        };
        let (c_group, c_label, c_tags, c_host, c_port, c_user) = (
            col(&["Groups", "Group", "Folder"]),
            col(&["Label", "Name", "Alias"]),
            col(&["Tags", "Tag"]),
            col(&["Hostname/IP", "Hostname", "Host", "Address", "IP"])
                .ok_or("the CSV needs an address column: Hostname, Host, Address or IP")?,
            col(&["Port"]),
            col(&["User", "Username", "Login"]),
        );
        let mut known = self.known();
        let mut added = 0;
        for rec in rdr.records() {
            let rec = rec.map_err(|e| e.to_string())?;
            let get = |c: Option<usize>| c.and_then(|i| rec.get(i)).unwrap_or("").trim().to_string();
            let address = get(Some(c_host));
            if address.is_empty() {
                continue;
            }
            let port = get(c_port).parse::<u16>().ok().filter(|p| *p != 22);
            if !known.insert((address.to_lowercase(), port)) {
                continue;
            }
            let group_name = get(c_group).replace('\\', "/");
            let group = if group_name.is_empty() { None } else { Some(self.group_id(&group_name)) };
            let label = get(c_label);
            let user = get(c_user);
            let tags = get(c_tags)
                .split([',', ';'])
                .map(|t| t.trim().to_string())
                .filter(|t| !t.is_empty())
                .collect();
            self.hosts.push(Host {
                id: new_id(),
                label: if label.is_empty() { address.clone() } else { label },
                address,
                port,
                user,
                group,
                tags,
                ..Default::default()
            });
            added += 1;
        }
        Ok(added)
    }
}

/// The argv for `ssh` for this host. Overrides only when set; otherwise ~/.ssh/config decides.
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
    fn ssh_config_from_another_file_connects_with_dash_f() {
        let dir = std::env::temp_dir().join(format!("cw-sshcfg-{}", new_id()));
        std::fs::create_dir_all(&dir).unwrap();
        let p = dir.join("work_config");
        std::fs::write(&p, "Host *\n  User x\nHost alpha beta\n  HostName 10.0.0.1\nHost !neg gamma\n").unwrap();
        let mut s = Store::default();
        assert_eq!(s.import_ssh_config(Some(p.to_str().unwrap())).unwrap(), 3);
        let abs = p.canonicalize().unwrap().to_string_lossy().into_owned();
        assert_eq!(ssh_args(&s.hosts[0]), vec!["-F".to_string(), abs, "alpha".into()]);
        assert_eq!(s.groups[0].name, "SSH config work_config");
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
