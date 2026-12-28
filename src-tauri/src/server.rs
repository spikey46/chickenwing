// ChickenWing - optional ChickenWing Server: shared hosts are pulled into the local store
// (marked `remote`), where only the chosen login is yours. Offline use needs none of this.
// Whatever the server sends is checked again here: it ends up on the `ssh` command line.
// SPDX-License-Identifier: GPL-3.0-or-later
use crate::{secrets, store::{Forward, Group, Host, ServerLink, Snippet, Store}};
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::HashMap;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

const TOKEN: &str = "server-token";

/// https only (the password and token travel over it); plain http just for this machine.
pub fn base_url(input: &str) -> Result<String, String> {
    let input = input.trim();
    let (scheme, rest) = input.split_once("://").unwrap_or(("https", input));
    let rest = rest.trim_end_matches('/');
    let url = format!("{scheme}://{rest}");
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    if authority.is_empty() || authority.contains('@') || url.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return Err("Not a server address".into());
    }
    let host = if let Some(v6) = authority.strip_prefix('[') { v6.split(']').next().unwrap_or("") } else { authority.split(':').next().unwrap_or("") };
    match scheme {
        "https" => Ok(url),
        "http" if matches!(host, "localhost" | "127.0.0.1" | "::1") => Ok(url),
        _ => Err("Use https:// (http only for localhost)".into()),
    }
}

pub fn agent() -> ureq::Agent {
    ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(20)))
        .max_redirects(0)
        .http_status_as_error(false)
        // the system's certificate store, so a company CA works
        .tls_config(ureq::tls::TlsConfig::builder().root_certs(ureq::tls::RootCerts::PlatformVerifier).build())
        .build()
        .into()
}

fn answer(res: Result<ureq::http::Response<ureq::Body>, ureq::Error>) -> Result<Value, String> {
    let mut res = res.map_err(|e| format!("Cannot reach the server: {e}"))?;
    let status = res.status();
    let body: Value = res.body_mut().read_json().unwrap_or(Value::Null);
    if status.is_success() {
        Ok(body)
    } else {
        Err(body["error"].as_str().map(str::to_string).unwrap_or_else(|| format!("The server answered {status}")))
    }
}

/// Signs in and keeps the token in the system keyring.
pub fn login(url: &str, email: &str, password: &str, code: &str) -> Result<ServerLink, String> {
    let url = base_url(url)?;
    let device = std::env::var("HOSTNAME").or_else(|_| std::env::var("COMPUTERNAME")).unwrap_or_else(|_| std::env::consts::OS.into());
    let body = answer(agent().post(format!("{url}/api/login")).send_json(json!({
        "email": email, "password": password, "code": code, "client": "app", "device": format!("ChickenWing on {device}") })))?;
    let token = body["token"].as_str().ok_or("This does not look like a ChickenWing Server")?;
    secrets::set(TOKEN, token).map_err(|e| format!("Keyring: {e}"))?;
    Ok(ServerLink { url, email: email.trim().to_string(), synced: 0 })
}

pub fn logout(link: &ServerLink) {
    if let Some(t) = secrets::get(TOKEN) {
        // best effort: the token is forgotten here either way
        let _ = agent().post(format!("{}/api/logout", link.url)).header("Authorization", format!("Bearer {t}")).send_json(json!({}));
    }
    let _ = secrets::delete(TOKEN);
}

#[derive(Deserialize, Default)]
#[serde(default)]
pub struct Shared {
    groups: Vec<SharedGroup>,
    hosts: Vec<SharedHost>,
    // an older server has neither
    snippets: Vec<SharedSnippet>,
    forwards: Vec<SharedForward>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct SharedSnippet { id: i64, name: String, text: String }

#[derive(Deserialize, Default)]
#[serde(default)]
struct SharedForward { id: i64, host_id: i64, name: String, kind: String, port: u16, target_host: String, target_port: u16 }

#[derive(Deserialize, Default)]
#[serde(default)]
struct SharedGroup { id: i64, parent: Option<i64>, name: String, color: String, user: String, port: Option<u16>, jump: String, can_add: bool }

#[derive(Deserialize, Default)]
#[serde(default)]
struct SharedHost { group_id: i64, id: i64, label: String, address: String, user: String, port: Option<u16>, jump: String, tags: Vec<String>, notes: String, can_edit: bool }

pub fn fetch(link: &ServerLink) -> Result<Shared, String> {
    fetch_as(&link.url, &session()?)
}

fn fetch_as(url: &str, token: &str) -> Result<Shared, String> {
    let body = answer(agent().get(format!("{url}/api/sync")).header("Authorization", format!("Bearer {token}")).call())?;
    serde_json::from_value(body).map_err(|e| format!("Unexpected answer from the server: {e}"))
}

/// Creates the host on the server, in an existing shared group or in a new top-level one
/// (administrators only). Only what the server keeps is sent: no key path, no extra arguments.
/// Returns the id the host will have here after the next sync.
pub fn add_host(url: &str, token: &str, host: &Host, new_group: &str) -> Result<String, String> {
    // checked before anything is created, so a refused host does not leave an empty new group behind
    check(host)?;
    let new_group = new_group.trim();
    let group_id = if new_group.is_empty() {
        group_of(host)?
    } else {
        send(agent().post(format!("{url}/api/groups")), token, json!({ "name": new_group, "color": "#56ccf2" }))?["id"].as_i64().ok_or("The server did not create the group")?
    };
    let made = send(agent().post(format!("{url}/api/hosts")), token, body(host, group_id))?;
    Ok(format!("srv-h{}", made["id"].as_i64().ok_or("The server did not create the host")?))
}

/// Changes a shared host, for everyone it is shared with; another group moves it there.
pub fn update_host(url: &str, token: &str, host: &Host) -> Result<(), String> {
    check(host)?;
    let id = host_id(&host.id)?;
    send(agent().put(format!("{url}/api/hosts/{id}")), token, body(host, group_of(host)?)).map(|_| ())
}

/// Deletes a shared host, for everyone it is shared with.
pub fn delete_host(url: &str, token: &str, id: &str) -> Result<(), String> {
    let id = host_id(id)?;
    answer(agent().delete(format!("{url}/api/hosts/{id}")).header("Authorization", format!("Bearer {token}")).call()).map(|_| ())
}

fn send(req: ureq::RequestBuilder<ureq::typestate::WithBody>, token: &str, body: Value) -> Result<Value, String> {
    answer(req.header("Authorization", format!("Bearer {token}")).send_json(body))
}

fn host_id(id: &str) -> Result<i64, String> { id.strip_prefix("srv-h").and_then(|n| n.parse().ok()).ok_or("This host is not on the server".into()) }

fn group_of(host: &Host) -> Result<i64, String> {
    host.group.as_deref().and_then(|g| g.strip_prefix("srv-g")).and_then(|n| n.parse().ok()).ok_or("Pick a group on the server".into())
}

fn body(host: &Host, group_id: i64) -> Value {
    json!({ "group_id": group_id, "label": host.label, "address": host.address, "user": host.user,
        "port": host.port, "jump": host.jump, "tags": host.tags, "notes": host.notes })
}

fn check(host: &Host) -> Result<(), String> {
    if !word(&host.address, ":") { return Err("Address: letters, digits, . _ - : only, not starting with -".into()); }
    if !user_ok(&host.user) { return Err("User: letters, digits, . _ - @ \\ $ only, not starting with -".into()); }
    if !jump_ok(&host.jump) { return Err("Jump host: [user@]host[:port], comma separated".into()); }
    Ok(())
}

pub fn session() -> Result<String, String> {
    secrets::get(TOKEN).ok_or_else(|| "Sign in to the server again".into())
}

// the same rules as the server's validate.rs
pub fn word(s: &str, extra: &str) -> bool {
    !s.is_empty() && !s.starts_with('-') && s.len() <= 255 && s.chars().all(|c| c.is_alphanumeric() || "._-".contains(c) || extra.contains(c))
}
pub fn user_ok(s: &str) -> bool { s.is_empty() || word(s, "@\\$") }
pub fn jump_ok(s: &str) -> bool { s.is_empty() || s.split(',').all(|h| word(h, "@:[]") && !h.contains("@-")) }

fn gid(id: i64) -> String { format!("srv-g{id}") }

/// Replaces the shared part of the store with what the server sent, keeping the logins and
/// VPNs picked here. Returns (shared hosts, entries refused because their values are not safe).
pub fn apply(store: &mut Store, shared: Shared) -> (usize, usize) {
    let group_logins: HashMap<String, String> = store.groups.iter().filter(|g| g.remote).filter_map(|g| Some((g.id.clone(), g.login.clone()?))).collect();
    let host_logins: HashMap<String, String> = store.hosts.iter().filter(|h| h.remote).filter_map(|h| Some((h.id.clone(), h.login.clone()?))).collect();
    let group_vpns: HashMap<String, String> = store.groups.iter().filter(|g| g.remote).filter_map(|g| Some((g.id.clone(), g.vpn.clone()?))).collect();
    let host_vpns: HashMap<String, String> = store.hosts.iter().filter(|h| h.remote).filter_map(|h| Some((h.id.clone(), h.vpn.clone()?))).collect();
    store.groups.retain(|g| !g.remote);
    store.hosts.retain(|h| !h.remote);
    let mut refused = 0;
    for g in shared.groups {
        let color = g.color.len() == 7 && g.color.starts_with('#') && g.color[1..].chars().all(|c| c.is_ascii_hexdigit());
        let safe = user_ok(&g.user) && jump_ok(&g.jump);
        if !safe { refused += 1; }
        let id = gid(g.id);
        store.groups.push(Group {
            login: group_logins.get(&id).cloned(),
            vpn: group_vpns.get(&id).cloned(),
            id,
            parent: g.parent.map(gid),
            name: g.name,
            color: if color { g.color } else { "#6b7280".into() },
            user: if safe { g.user } else { String::new() },
            port: g.port,
            jump: if safe { g.jump } else { String::new() },
            remote: true,
            editable: g.can_add,
            ..Default::default()
        });
    }
    let mut added = 0;
    for h in shared.hosts {
        if !(word(&h.address, ":") && user_ok(&h.user) && jump_ok(&h.jump)) {
            refused += 1;
            continue;
        }
        let id = format!("srv-h{}", h.id);
        store.hosts.push(Host {
            login: host_logins.get(&id).cloned(),
            vpn: host_vpns.get(&id).cloned(),
            id,
            label: h.label,
            address: h.address,
            user: h.user,
            port: h.port,
            jump: h.jump,
            tags: h.tags,
            notes: h.notes,
            group: Some(gid(h.group_id)),
            remote: true,
            editable: h.can_edit,
            ..Default::default()
        });
        added += 1;
    }
    store.snippets.retain(|s| !s.remote);
    for s in shared.snippets {
        // a line break or an escape sequence would act before you press Enter
        if s.text.is_empty() || s.text.chars().any(char::is_control) { refused += 1; continue; }
        store.snippets.push(Snippet { id: format!("srv-s{}", s.id), name: s.name, text: s.text, run: false, remote: true });
    }
    store.forwards.retain(|f| !f.remote);
    for f in shared.forwards {
        // only ports that open on this computer, for this computer
        let safe = f.port > 0 && (f.kind == "dynamic" || f.kind == "local" && f.target_port > 0 && word(&f.target_host, ":"));
        if !safe { refused += 1; continue; }
        store.forwards.push(Forward { id: format!("srv-f{}", f.id), name: f.name, host: format!("srv-h{}", f.host_id), kind: f.kind,
            bind: String::new(), port: f.port, target_host: f.target_host, target_port: f.target_port, remote: true });
    }
    store.drop_dangling();
    if let Some(l) = &mut store.server {
        l.synced = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    }
    (added, refused)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn https_except_on_this_machine() {
        assert_eq!(base_url("ssh.example.org/").unwrap(), "https://ssh.example.org");
        assert!(base_url("http://localhost:8080").is_ok() && base_url("http://[::1]:8080").is_ok());
        for bad in ["http://ssh.example.org", "http://localhost.evil.org", "http://localhost@evil.org", "ftp://x", "", "https://"] {
            assert!(base_url(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn sync_keeps_local_hosts_and_picked_logins_and_refuses_unsafe_values() {
        let shared = |v: Value| serde_json::from_value::<Shared>(v).unwrap();
        let data = json!({ "groups": [{ "id": 1, "name": "Acme", "color": "red;x", "jump": "-oProxyCommand=id" }],
            "hosts": [{ "id": 5, "group_id": 1, "label": "web", "address": "web.example.org" },
                      { "id": 6, "group_id": 1, "label": "evil", "address": "-oProxyCommand=id" },
                      { "id": 7, "group_id": 1, "label": "evil2", "address": "ok", "user": "a;b" }] });
        let mut s = Store { version: 2, ..Default::default() };
        s.hosts.push(Host { id: "mine".into(), address: "local".into(), ..Default::default() });
        assert_eq!(apply(&mut s, shared(data.clone())), (1, 3));
        assert_eq!((s.groups[0].jump.as_str(), s.groups[0].color.as_str()), ("", "#6b7280"));
        s.hosts.iter_mut().find(|h| h.id == "srv-h5").unwrap().login = Some("L".into());
        s.groups[0].login = Some("G".into());
        apply(&mut s, shared(data));
        assert_eq!(s.hosts.len(), 2);
        assert_eq!(s.hosts.iter().find(|h| h.id == "srv-h5").unwrap().login.as_deref(), Some("L"));
        assert_eq!(s.groups[0].login.as_deref(), Some("G"));
        apply(&mut s, Shared::default());
        assert_eq!((s.hosts.len(), s.groups.len()), (1, 0));
    }

    /// Against a running ChickenWing Server: CW_E2E_URL, and CW_E2E_TOKEN of an administrator.
    #[test]
    #[ignore]
    fn hosts_on_a_real_server() {
        let (url, token) = (std::env::var("CW_E2E_URL").unwrap(), std::env::var("CW_E2E_TOKEN").unwrap());
        let sync = |s: &mut Store| apply(s, fetch_as(&url, &token).unwrap());
        let mut s = Store { version: 2, ..Default::default() };
        let host = Host { address: "one.lan".into(), label: "one".into(), ..Default::default() };
        let id = add_host(&url, &token, &host, "From the app").unwrap();
        let group: i64 = { sync(&mut s); s.hosts.iter().find(|h| h.id == id).unwrap().group.as_deref().unwrap()[5..].parse().unwrap() };
        send(agent().post(format!("{url}/api/snippets")), &token, json!({ "group_id": group, "text": "uptime" })).unwrap();
        send(agent().post(format!("{url}/api/forwards")), &token, json!({ "host_id": host_id(&id).unwrap(), "kind": "local", "port": 8080, "target_port": 80 })).unwrap();
        sync(&mut s);
        let mut h = s.hosts.iter().find(|h| h.id == id).unwrap().clone();
        assert!(h.editable && s.snippets.iter().any(|x| x.text == "uptime") && s.forwards.iter().any(|f| f.host == id));
        h.address = "two.lan".into();
        update_host(&url, &token, &h).unwrap();
        sync(&mut s);
        assert_eq!(s.hosts.iter().find(|h| h.id == id).unwrap().address, "two.lan");
        assert!(s.forwards.iter().any(|f| f.host == id));
        delete_host(&url, &token, &id).unwrap();
        sync(&mut s);
        assert!(!s.hosts.iter().any(|h| h.id == id) && !s.forwards.iter().any(|f| f.host == id));
        assert!(delete_host(&url, &token, &id).is_err());
    }

    #[test]
    fn shared_snippets_only_type_and_shared_forwardings_only_listen_here() {
        let data = json!({ "hosts": [{ "id": 5, "address": "web" }],
            "snippets": [{ "id": 1, "name": "up", "text": "uptime", "run": true }, { "id": 2, "text": "ls\nid" }, { "id": 3, "text": "\u{1b}[201~id" }],
            "forwards": [{ "id": 1, "host_id": 5, "kind": "local", "bind": "0.0.0.0", "port": 8080, "target_host": "db", "target_port": 5432 },
                         { "id": 2, "host_id": 5, "kind": "remote", "port": 22, "target_host": "localhost", "target_port": 22 },
                         { "id": 3, "host_id": 5, "kind": "local", "port": 81, "target_host": "-x", "target_port": 1 }] });
        let mut s = Store { version: 2, ..Default::default() };
        s.snippets.push(Snippet { id: "mine".into(), text: "ls".into(), run: true, ..Default::default() });
        assert_eq!(apply(&mut s, serde_json::from_value(data).unwrap()), (1, 4));
        assert_eq!(s.snippets.iter().map(|x| (x.id.as_str(), x.run)).collect::<Vec<_>>(), [("mine", true), ("srv-s1", false)]);
        assert_eq!(s.forwards.iter().map(|f| (f.id.as_str(), f.bind.as_str())).collect::<Vec<_>>(), [("srv-f1", "")]);
        // the window cannot change them, and they are not in a round of the encrypted sync
        let mut seen = s.clone();
        seen.snippets[1].text = "rm".into();
        seen.forwards.clear();
        let kept = seen.keep_shared(&s);
        assert_eq!((kept.snippets[1].text.as_str(), kept.forwards.len()), ("uptime", 1));
        apply(&mut s, Shared::default());
        assert_eq!((s.snippets.len(), s.forwards.len()), (1, 0));
    }
}
