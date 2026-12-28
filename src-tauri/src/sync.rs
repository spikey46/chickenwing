// ChickenWing - encrypted sync between your own computers, without a ChickenWing Server: one
// file on a WebDAV folder or in a git repository. It is encrypted here with your passphrase
// (Argon2id, XChaCha20-Poly1305), so whoever keeps it sees only its size.
//
// One round: `fetch` the file (slow), `merge` it with what is here (quick, saved at once),
// `push` the result (slow; "someone was faster" = start over). The last state both sides agreed
// on is kept as the base, so a host deleted on one computer is not brought back by the other.
// SPDX-License-Identifier: GPL-3.0-or-later

use crate::store::{Forward, Group, Host, Login, Snippet, Store, SyncLink, Vpn};
use argon2::{Algorithm, Argon2, Params, Version};
use base64::{Engine, engine::general_purpose::STANDARD as B64};
use chacha20poly1305::{AeadCore, KeyInit, XChaCha20Poly1305, XNonce, aead::{Aead, OsRng, Payload}};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::io::Write;
use std::path::PathBuf;
use std::process::{Command, Stdio};

/// Goes up when an older ChickenWing would lose something by writing the file back.
const FORMAT: u32 = 1;
const NAME: &str = "chickenwing.enc";
const BRANCH: &str = "refs/heads/chickenwing-sync";
const MAX_FILE: u64 = 32 * 1024 * 1024;

// ---------------------------------------------------------------------------------------------
// Encryption

#[derive(Serialize, Deserialize)]
struct Sealed { chickenwing: u32, memory: u32, rounds: u32, salt: String, nonce: String, data: String }

fn key(pass: &str, salt: &[u8], memory: u32, rounds: u32) -> Result<[u8; 32], String> {
    // the file says how it was made: do not let it ask for all of the memory
    if !(8 * 1024..=1024 * 1024).contains(&memory) || !(1..=20).contains(&rounds) { return Err("The sync file is damaged".into()); }
    let mut k = [0u8; 32];
    Argon2::new(Algorithm::Argon2id, Version::V0x13, Params::new(memory, rounds, 1, Some(32)).map_err(|e| e.to_string())?)
        .hash_password_into(pass.as_bytes(), salt, &mut k).map_err(|e| e.to_string())?;
    Ok(k)
}

fn aad(s: &Sealed) -> Vec<u8> { format!("chickenwing-sync {} {} {} {}", s.chickenwing, s.memory, s.rounds, s.salt).into_bytes() }

fn seal(pass: &str, text: &[u8]) -> Result<Vec<u8>, String> {
    let salt = XChaCha20Poly1305::generate_nonce(&mut OsRng); // 24 random bytes
    let nonce = XChaCha20Poly1305::generate_nonce(&mut OsRng);
    let mut s = Sealed { chickenwing: FORMAT, memory: 64 * 1024, rounds: 3, salt: B64.encode(salt), nonce: B64.encode(nonce), data: String::new() };
    let k = key(pass, &salt, s.memory, s.rounds)?;
    let data = XChaCha20Poly1305::new(&k.into()).encrypt(&nonce, Payload { msg: text, aad: &aad(&s) }).map_err(|_| "Encryption failed")?;
    s.data = B64.encode(data);
    serde_json::to_vec_pretty(&s).map_err(|e| e.to_string())
}

fn unseal(pass: &str, file: &[u8]) -> Result<Vec<u8>, String> {
    let s: Sealed = serde_json::from_slice(file).map_err(|_| "The file there is not a ChickenWing sync file")?;
    if s.chickenwing > FORMAT { return Err("The sync file was written by a newer ChickenWing: update this one first".into()); }
    let b = |t: &str| B64.decode(t).map_err(|_| "The sync file is damaged".to_string());
    let nonce = b(&s.nonce)?;
    if nonce.len() != 24 { return Err("The sync file is damaged".into()); }
    let k = key(pass, &b(&s.salt)?, s.memory, s.rounds)?;
    XChaCha20Poly1305::new(&k.into()).decrypt(XNonce::from_slice(&nonce), Payload { msg: &b(&s.data)?, aad: &aad(&s) })
        .map_err(|_| "Wrong passphrase (or the sync file is damaged)".into())
}

// ---------------------------------------------------------------------------------------------
// What is synced, and merging it

/// Your own entries. Not the ones a ChickenWing Server shares, not the links to servers, and
/// not whether a password is saved or a VPN switched off: that is a matter of each computer.
fn own(s: &Store) -> Store {
    let mut o = Store { version: s.version, groups: s.groups.clone(), hosts: s.hosts.clone(), logins: s.logins.clone(),
        vpns: s.vpns.clone(), snippets: s.snippets.clone(), forwards: s.forwards.clone(), ..Default::default() };
    o.groups.retain(|g| !g.remote);
    o.hosts.retain(|h| !h.remote);
    o.snippets.retain(|s| !s.remote);
    o.forwards.retain(|f| !f.remote && !of_server(&f.host));
    for l in &mut o.logins { l.has_password = false; }
    for v in &mut o.vpns { v.off = false; } // a computer at work is on the inside already
    o
}

fn of_server(host: &str) -> bool { host.starts_with("srv-h") }

trait Entry: Clone + Serialize { fn id(&self) -> &str; }
macro_rules! entry { ($($t:ty),*) => { $(impl Entry for $t { fn id(&self) -> &str { &self.id } })* } }
entry!(Group, Host, Login, Vpn, Snippet, Forward);

fn by_id<T: Entry>(l: &[T]) -> HashMap<&str, serde_json::Value> {
    l.iter().map(|x| (x.id(), serde_json::to_value(x).unwrap_or_default())).collect()
}

/// Three-way: a side that did not change an entry since the base takes the other's version, also
/// when that is "deleted". Changed on both: this computer wins, and a change wins over a delete.
fn merge_list<T: Entry>(base: &[T], here: &[T], there: &[T], conflicts: &mut usize) -> Vec<T> {
    let (b, h, t) = (by_id(base), by_id(here), by_id(there));
    let theirs: HashMap<&str, &T> = there.iter().map(|x| (x.id(), x)).collect();
    let mut out = Vec::new();
    for x in here {
        let id = x.id();
        let (was, mine, other) = (b.get(id), h.get(id), t.get(id));
        if mine == other || was == other { out.push(x.clone()); } // the same, or only changed here
        else if was == mine { if let Some(o) = theirs.get(id) { out.push((*o).clone()); } } // only changed there
        else { *conflicts += usize::from(other.is_some()); out.push(x.clone()); }
    }
    for x in there {
        let id = x.id();
        if !h.contains_key(id) && b.get(id) != t.get(id) { out.push(x.clone()); } // new there, or changed there and deleted here
    }
    out
}

fn merge(base: &Store, here: &Store, there: &Store) -> (Store, usize) {
    let mut n = 0;
    let mut m = Store {
        version: here.version.max(there.version),
        groups: merge_list(&base.groups, &here.groups, &there.groups, &mut n),
        hosts: merge_list(&base.hosts, &here.hosts, &there.hosts, &mut n),
        logins: merge_list(&base.logins, &here.logins, &there.logins, &mut n),
        vpns: merge_list(&base.vpns, &here.vpns, &there.vpns, &mut n),
        snippets: merge_list(&base.snippets, &here.snippets, &there.snippets, &mut n),
        forwards: merge_list(&base.forwards, &here.forwards, &there.forwards, &mut n),
        ..Default::default()
    };
    // one side may have deleted what the other began to use
    m.drop_dangling();
    let logins: HashSet<String> = m.logins.iter().map(|l| l.id.clone()).collect();
    let known = |l: &Option<String>| l.as_ref().is_none_or(|l| logins.contains(l));
    for g in &mut m.groups { if !known(&g.login) { g.login = None; } }
    for h in &mut m.hosts { if !known(&h.login) { h.login = None; } }
    (m, n)
}

/// The same entries, in whatever order.
fn same(a: &Store, b: &Store) -> bool {
    by_id(&a.groups) == by_id(&b.groups) && by_id(&a.hosts) == by_id(&b.hosts) && by_id(&a.logins) == by_id(&b.logins)
        && by_id(&a.vpns) == by_id(&b.vpns) && by_id(&a.snippets) == by_id(&b.snippets) && by_id(&a.forwards) == by_id(&b.forwards)
}

/// The file as it was fetched.
pub struct Fetched {
    /// None = there is no file yet.
    store: Option<Store>,
    /// WebDAV: the ETag; git: the commit. For "nobody was faster" when writing.
    mark: Option<String>,
}

impl Fetched {
    pub fn exists(&self) -> bool { self.store.is_some() }
}

#[derive(Serialize, Debug)]
pub struct Merged {
    pub store: Store,
    /// Something came from the other side.
    pub changed: bool,
    /// Entries changed on both sides; the version of this computer was kept.
    pub conflicts: usize,
    /// There is something to send.
    pub push: bool,
}

/// `now` = the whole store of this computer; the result is what it should be from now on, plus
/// what goes into the file. `has_password` tells whether this keyring holds a login's password.
pub fn merge_into(now: Store, fetched: &Fetched, base: Option<Store>, has_password: impl Fn(&str) -> bool) -> (Merged, Store) {
    let here = own(&now);
    let (mut merged, conflicts) = match &fetched.store {
        // without the file there is nothing the base could tell about
        None => (here.clone(), 0),
        Some(there) => merge(&base.unwrap_or_default(), &here, there),
    };
    merged.version = here.version;
    let changed = !same(&merged, &here);
    let push = fetched.store.as_ref().is_none_or(|there| !same(&merged, there));
    let mut store = now;
    let kept: HashMap<String, bool> = store.logins.iter().map(|l| (l.id.clone(), l.has_password)).collect();
    let mut m = merged.clone();
    for v in &mut m.vpns { v.off = store.vpn_off(Some(&v.id)); }
    for l in &mut m.logins { l.has_password = kept.get(&l.id).copied().unwrap_or_else(|| has_password(&l.id)); }
    store.groups = m.groups.into_iter().chain(store.groups.into_iter().filter(|g| g.remote)).collect();
    store.hosts = m.hosts.into_iter().chain(store.hosts.into_iter().filter(|h| h.remote)).collect();
    store.forwards = m.forwards.into_iter().chain(store.forwards.into_iter().filter(|f| of_server(&f.host))).collect();
    store.snippets = m.snippets.into_iter().chain(store.snippets.into_iter().filter(|s| s.remote)).collect();
    (store.logins, store.vpns) = (m.logins, m.vpns);
    store.drop_dangling();
    (Merged { store, changed, conflicts, push }, merged)
}

// ---------------------------------------------------------------------------------------------
// Where the file is

fn dir() -> Result<PathBuf, String> { Ok(dirs::config_dir().ok_or("no config directory")?.join("chickenwing")) }
fn base_file() -> Result<PathBuf, String> { Ok(dir()?.join("sync-base.json")) }

pub fn load_base() -> Option<Store> { serde_json::from_slice(&std::fs::read(base_file().ok()?).ok()?).ok() }

pub fn save_base(s: &Store) -> Result<(), String> {
    let p = base_file()?;
    let tmp = p.with_extension("tmp");
    std::fs::write(&tmp, serde_json::to_vec(s).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
    std::fs::rename(&tmp, &p).map_err(|e| e.to_string())
}

pub fn forget_base() { if let Ok(p) = base_file() { let _ = std::fs::remove_file(p); } }

/// Checks the address as typed. WebDAV: https only, the password travels over it.
pub fn link(kind: &str, url: &str, user: &str) -> Result<SyncLink, String> {
    let url = match kind {
        "webdav" => crate::server::base_url(url)?,
        "git" => {
            let u = url.trim();
            // `ext::` would run a command
            if u.is_empty() || u.starts_with('-') || u.contains("::") || u.chars().any(char::is_control) { return Err("Not the address of a git repository".into()); }
            u.to_string()
        }
        k => return Err(format!("unknown kind of sync {k}")),
    };
    Ok(SyncLink { kind: kind.into(), url, user: user.trim().into(), synced: 0 })
}

pub struct Place<'a> {
    pub link: &'a SyncLink,
    pub password: Option<String>,
    pub passphrase: String,
    /// Lets git and its ssh ask through the app.
    pub prepare: &'a dyn Fn(&mut Command) -> Result<(), String>,
    /// Where the local git objects are kept.
    pub repo: PathBuf,
}

pub fn repo_dir() -> Result<PathBuf, String> { Ok(dir()?.join("sync.git")) }

#[derive(Debug, PartialEq)]
pub enum Push { Done, Behind }

impl Place<'_> {
    pub fn fetch(&self) -> Result<Fetched, String> {
        let (file, mark) = if self.link.kind == "git" { self.git_fetch()? } else { self.dav_fetch()? };
        let store = match file {
            Some(f) => Some(serde_json::from_slice(&unseal(&self.passphrase, &f)?).map_err(|e| format!("The sync file is damaged: {e}"))?),
            None => None,
        };
        Ok(Fetched { store, mark })
    }

    pub fn push(&self, content: &Store, over: &Fetched) -> Result<Push, String> {
        let file = seal(&self.passphrase, &serde_json::to_vec(content).map_err(|e| e.to_string())?)?;
        if self.link.kind == "git" { self.git_push(&file, over.mark.as_deref()) } else { self.dav_push(&file, over) }
    }

    fn dav_url(&self) -> String { format!("{}/{NAME}", self.link.url) }
    fn dav_auth(&self) -> String { format!("Basic {}", B64.encode(format!("{}:{}", self.link.user, self.password.as_deref().unwrap_or("")))) }

    fn dav_fetch(&self) -> Result<(Option<Vec<u8>>, Option<String>), String> {
        let mut res = crate::server::agent().get(self.dav_url()).header("Authorization", self.dav_auth()).call().map_err(|e| format!("Cannot reach the WebDAV server: {e}"))?;
        match res.status().as_u16() {
            200 => {}
            404 => return Ok((None, None)),
            s => return Err(dav_error(s)),
        }
        let etag = res.headers().get("etag").and_then(|e| e.to_str().ok()).map(String::from);
        Ok((Some(res.body_mut().with_config().limit(MAX_FILE).read_to_vec().map_err(|e| e.to_string())?), etag))
    }

    fn dav_push(&self, file: &[u8], over: &Fetched) -> Result<Push, String> {
        let mut req = crate::server::agent().put(self.dav_url()).header("Authorization", self.dav_auth()).header("Content-Type", "application/octet-stream");
        // a weak ETag cannot be compared this way
        match (&over.mark, &over.store) {
            (Some(e), _) if !e.starts_with("W/") => req = req.header("If-Match", e),
            (_, None) => req = req.header("If-None-Match", "*"),
            _ => {}
        }
        let res = req.send(file).map_err(|e| format!("Cannot reach the WebDAV server: {e}"))?;
        match res.status().as_u16() {
            200..=299 => Ok(Push::Done),
            412 => Ok(Push::Behind),
            s => Err(dav_error(s)),
        }
    }

    fn git(&self, args: &[&str], input: &[u8]) -> Result<Vec<u8>, String> {
        let mut c = crate::child::background("git");
        c.arg("--git-dir").arg(&self.repo).args(args).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
        for v in ["GIT_DIR", "GIT_WORK_TREE", "GIT_INDEX_FILE"] { c.env_remove(v); }
        // who wrote it is nobody's business; the repository may be a hosted one
        for (k, v) in [("GIT_AUTHOR_NAME", "ChickenWing"), ("GIT_AUTHOR_EMAIL", "chickenwing@localhost"), ("GIT_COMMITTER_NAME", "ChickenWing"),
            ("GIT_COMMITTER_EMAIL", "chickenwing@localhost"), ("GIT_TERMINAL_PROMPT", "0"), ("LC_ALL", "C")] { c.env(k, v); }
        (self.prepare)(&mut c)?;
        let mut child = c.spawn().map_err(|e| if e.kind() == std::io::ErrorKind::NotFound { "git is not installed on this computer".into() } else { format!("git: {e}") })?;
        // from a thread: git may write before it has read everything
        let (mut stdin, input) = (child.stdin.take().ok_or("git")?, input.to_vec());
        std::thread::spawn(move || { let _ = stdin.write_all(&input); });
        let out = child.wait_with_output().map_err(|e| format!("git: {e}"))?;
        if out.status.success() { return Ok(out.stdout); }
        let err = String::from_utf8_lossy(&out.stderr);
        Err(format!("git: {}", err.lines().filter(|l| !l.trim().is_empty() && !l.starts_with("hint:")).take(4).collect::<Vec<_>>().join(" ")))
    }

    fn git_init(&self) -> Result<(), String> {
        if self.repo.join("HEAD").exists() { Ok(()) } else { self.git(&["init", "--quiet", "--bare"], b"").map(|_| ()) }
    }

    fn git_fetch(&self) -> Result<(Option<Vec<u8>>, Option<String>), String> {
        self.git_init()?;
        let list = self.git(&["ls-remote", "--", &self.link.url, BRANCH], b"")?;
        let Some(commit) = String::from_utf8_lossy(&list).split_whitespace().next().map(String::from) else { return Ok((None, None)) };
        self.git(&["fetch", "--quiet", "--depth=1", "--no-tags", "--", &self.link.url, BRANCH], b"")?;
        // what was fetched, not what was listed a moment ago
        let commit = String::from_utf8_lossy(&self.git(&["rev-parse", "FETCH_HEAD"], b"").or(Ok::<_, String>(commit.into_bytes()))?).trim().to_string();
        Ok((Some(self.git(&["cat-file", "blob", &format!("{commit}:{NAME}")], b"")?), Some(commit)))
    }

    fn git_push(&self, file: &[u8], parent: Option<&str>) -> Result<Push, String> {
        self.git_init()?;
        let line = |b: Vec<u8>| String::from_utf8_lossy(&b).trim().to_string();
        let blob = line(self.git(&["hash-object", "-w", "--stdin"], file)?);
        let tree = line(self.git(&["mktree"], format!("100644 blob {blob}\t{NAME}\n").as_bytes())?);
        let mut args = vec!["commit-tree", &tree, "-m", "ChickenWing sync"];
        if let Some(p) = parent { args.extend(["-p", p]); }
        let commit = line(self.git(&args, b"")?);
        // the lease: only over the commit we merged with (empty = the branch must not exist)
        let lease = format!("--force-with-lease={BRANCH}:{}", parent.unwrap_or(""));
        match self.git(&["push", "--quiet", &lease, "--", &self.link.url, &format!("{commit}:{BRANCH}")], b"") {
            Ok(_) => Ok(Push::Done),
            Err(e) if ["stale info", "fetch first", "non-fast-forward", "cannot lock ref"].iter().any(|w| e.contains(w)) => Ok(Push::Behind),
            Err(e) => Err(e),
        }
    }
}

fn dav_error(status: u16) -> String {
    match status {
        401 | 403 => "The WebDAV server refused the user name or password".into(),
        404 | 409 => "There is no such folder on the WebDAV server: create it first".into(),
        301 | 302 | 307 | 308 => "The WebDAV server sends to another address: use that one".into(),
        507 => "The WebDAV server has no space left".into(),
        s => format!("The WebDAV server answered {s}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn host(id: &str, address: &str) -> Host { Host { id: id.into(), label: id.into(), address: address.into(), ..Default::default() } }
    fn hosts(l: &[(&str, &str)]) -> Store { Store { version: 2, hosts: l.iter().map(|(i, a)| host(i, a)).collect(), ..Default::default() } }
    fn list(s: &Store) -> Vec<(&str, &str)> { s.hosts.iter().map(|h| (h.id.as_str(), h.address.as_str())).collect() }

    #[test]
    fn only_the_passphrase_opens_it() {
        let f = seal("correct horse", b"hosts").unwrap();
        assert!(!String::from_utf8_lossy(&f).contains("hosts"));
        assert_eq!(unseal("correct horse", &f).unwrap(), b"hosts");
        assert!(unseal("wrong", &f).unwrap_err().contains("passphrase"));
        let change = |k: &str, v: serde_json::Value| { let mut s: serde_json::Value = serde_json::from_slice(&f).unwrap(); s[k] = v; serde_json::to_vec(&s).unwrap() };
        assert!(unseal("correct horse", &change("rounds", 2.into())).is_err());
        assert!(unseal("correct horse", &change("memory", u32::MAX.into())).unwrap_err().contains("damaged"));
        assert!(unseal("correct horse", &change("chickenwing", 99.into())).unwrap_err().contains("newer"));
        assert!(unseal("correct horse", b"<html>").unwrap_err().contains("not a ChickenWing"));
    }

    #[test]
    fn three_way_merge() {
        let base = hosts(&[("same", "1"), ("del-here", "1"), ("del-there", "1"), ("edit-here", "1"), ("edit-there", "1"), ("both", "1"), ("edit-del", "1"), ("del-edit", "1")]);
        let here = hosts(&[("same", "1"), ("del-there", "1"), ("edit-here", "2"), ("edit-there", "1"), ("both", "here"), ("edit-del", "2"), ("new-here", "1")]);
        let there = hosts(&[("new-there", "1"), ("same", "1"), ("del-here", "1"), ("edit-here", "1"), ("edit-there", "2"), ("both", "there"), ("del-edit", "2")]);
        let (m, n) = merge(&base, &here, &there);
        assert_eq!(list(&m), [("same", "1"), ("edit-here", "2"), ("edit-there", "2"), ("both", "here"), ("edit-del", "2"), ("new-here", "1"), ("new-there", "1"), ("del-edit", "2")]);
        assert_eq!(n, 1);
        // the first time there is no base: everything of both
        assert_eq!(merge(&Store::default(), &hosts(&[("a", "1")]), &hosts(&[("b", "1")])).0.hosts.len(), 2);
    }

    #[test]
    fn shared_entries_and_saved_passwords_stay_on_this_computer() {
        let mut now = hosts(&[("mine", "1")]);
        now.hosts.push(Host { remote: true, ..host("srv-h1", "shared") });
        now.logins.push(Login { id: "L".into(), has_password: true, ..Default::default() });
        now.forwards.push(Forward { id: "f".into(), host: "srv-h1".into(), ..Default::default() });
        now.vpns.push(Vpn { id: "V".into(), off: true, ..Default::default() });
        now.sync = Some(SyncLink { kind: "git".into(), ..Default::default() });
        let there = Store { logins: vec![Login { id: "L".into(), ..Default::default() }, Login { id: "N".into(), ..Default::default() }], ..hosts(&[("other", "1")]) };
        let (m, file) = merge_into(now, &Fetched { store: Some(there), mark: None }, None, |id| id == "N");
        assert!(m.changed && m.push);
        assert_eq!(list(&file), [("mine", "1"), ("other", "1")]);
        assert!(file.sync.is_none() && file.forwards.is_empty() && file.logins.iter().all(|l| !l.has_password));
        assert_eq!(list(&m.store), [("mine", "1"), ("other", "1"), ("srv-h1", "shared")]);
        assert!(m.store.sync.is_some() && m.store.forwards.len() == 1 && m.store.logins.iter().all(|l| l.has_password));
        assert!(m.store.vpns[0].off && !file.vpns[0].off);
        // the next round has nothing to do
        let (again, _) = merge_into(m.store, &Fetched { store: Some(file.clone()), mark: None }, Some(file), |_| false);
        assert!(!again.changed && !again.push);
    }

    #[test]
    fn a_login_deleted_there_is_unpicked_here() {
        let l = Login { id: "L".into(), ..Default::default() };
        let base = Store { logins: vec![l.clone()], ..hosts(&[("a", "1")]) };
        let mut here = base.clone();
        here.hosts[0].login = Some("L".into());
        assert_eq!(merge(&base, &here, &hosts(&[("a", "1")])).0.hosts[0].login, None);
    }

    /// Two computers against one place, both changing it at once.
    fn round_trip(link: SyncLink, tmp: &std::path::Path) {
        let place = |n: &str| Place { link: &link, password: Some("pw".into()), passphrase: "correct horse".into(), prepare: &|_| Ok(()), repo: tmp.join(n) };
        let (a, b) = (place("a.git"), place("b.git"));
        let empty = a.fetch().unwrap();
        assert!(empty.store.is_none());
        assert_eq!(a.push(&hosts(&[("a", "1")]), &empty).unwrap(), Push::Done);
        assert_eq!(b.push(&hosts(&[("b", "1")]), &empty).unwrap(), Push::Behind); // it has appeared meanwhile
        let (fa, fb) = (a.fetch().unwrap(), b.fetch().unwrap());
        assert_eq!(list(fb.store.as_ref().unwrap()), [("a", "1")]);
        assert_eq!(b.push(&hosts(&[("a", "1"), ("b", "1")]), &fb).unwrap(), Push::Done);
        assert_eq!(a.push(&hosts(&[]), &fa).unwrap(), Push::Behind);
        assert_eq!(list(a.fetch().unwrap().store.as_ref().unwrap()), [("a", "1"), ("b", "1")]);
        assert!(Place { passphrase: "wrong".into(), ..place("c.git") }.fetch().err().unwrap().contains("passphrase"));
    }

    #[test]
    fn over_git() {
        let tmp = std::env::temp_dir().join(format!("cw-sync-{}", crate::store::new_id()));
        std::fs::create_dir_all(&tmp).unwrap();
        let repo = tmp.join("there.git");
        assert!(Command::new("git").args(["init", "--quiet", "--bare"]).arg(&repo).status().unwrap().success());
        round_trip(link("git", repo.to_str().unwrap(), "").unwrap(), &tmp);
        std::fs::remove_dir_all(tmp).unwrap();
        for bad in ["", "--upload-pack=id", "ext::sh -c id"] { assert!(link("git", bad, "").is_err(), "{bad}"); }
        assert!(link("webdav", "http://dav.example.org", "").is_err());
    }

    #[test]
    fn over_webdav() {
        // as much of a WebDAV server as this needs: one file with an ETag
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/dav", l.local_addr().unwrap());
        std::thread::spawn(move || {
            use std::io::{BufRead, BufReader, Read};
            let (mut file, mut version) = (None::<Vec<u8>>, 0);
            for s in l.incoming().flatten() {
                let mut r = BufReader::new(&s);
                let (mut head, mut len) = (Vec::new(), 0usize);
                loop {
                    let mut line = String::new();
                    r.read_line(&mut line).unwrap();
                    let line = line.trim().to_lowercase();
                    if line.is_empty() { break; }
                    if let Some(n) = line.strip_prefix("content-length:") { len = n.trim().parse().unwrap(); }
                    head.push(line);
                }
                let mut body = vec![0u8; len];
                r.read_exact(&mut body).unwrap();
                let has = |h: &str| head.contains(&h.to_string());
                assert!(has("authorization: basic b86chdw=".replace("b86chdw=", &B64.encode("me:pw").to_lowercase()).as_str()));
                let (status, etag, out) = if head[0].starts_with("get /dav/chickenwing.enc") {
                    match &file { Some(f) => ("200 OK", version, f.clone()), None => ("404 Not Found", 0, vec![]) }
                } else {
                    let ok = if file.is_some() { has(&format!("if-match: \"{version}\"")) } else { has("if-none-match: *") };
                    if ok { file = Some(body); version += 1; ("201 Created", version, vec![]) } else { ("412 Precondition Failed", version, vec![]) }
                };
                (&s).write_all(format!("HTTP/1.1 {status}\r\nETag: \"{etag}\"\r\nConnection: close\r\nContent-Length: {}\r\n\r\n", out.len()).as_bytes()).unwrap();
                (&s).write_all(&out).unwrap();
            }
        });
        round_trip(link("webdav", &url, "me").unwrap(), std::path::Path::new("."));
    }
}
