// ChickenWing - optional ChickenWing Server: shared hosts are pulled into the local store
// (marked `remote`), where only the chosen login is yours. Offline use needs none of this.
// Whatever the server sends is checked again here: it ends up on the `ssh` command line.
// SPDX-License-Identifier: GPL-3.0-or-later
use crate::{secrets, store::{Group, Host, ServerLink, Store}};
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

fn agent() -> ureq::Agent {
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
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct SharedGroup { id: i64, parent: Option<i64>, name: String, color: String, user: String, port: Option<u16>, jump: String, can_add: bool }

#[derive(Deserialize, Default)]
#[serde(default)]
struct SharedHost { group_id: i64, id: i64, label: String, address: String, user: String, port: Option<u16>, jump: String, tags: Vec<String>, notes: String }

pub fn fetch(link: &ServerLink) -> Result<Shared, String> {
    let token = secrets::get(TOKEN).ok_or("Sign in to the server again")?;
    let body = answer(agent().get(format!("{}/api/sync", link.url)).header("Authorization", format!("Bearer {token}")).call())?;
    serde_json::from_value(body).map_err(|e| format!("Unexpected answer from the server: {e}"))
}

/// Creates the host on the server, in an existing shared group or in a new top-level one
/// (administrators only). Only what the server keeps is sent: no key path, no extra arguments.
/// Returns the id the host will have here after the next sync.
pub fn add_host(url: &str, token: &str, host: &Host, new_group: &str) -> Result<String, String> {
    // checked before anything is created, so a refused host does not leave an empty new group behind
    if !word(&host.address, ":") { return Err("Address: letters, digits, . _ - : only, not starting with -".into()); }
    if !user_ok(&host.user) { return Err("User: letters, digits, . _ - @ \\ $ only, not starting with -".into()); }
    if !jump_ok(&host.jump) { return Err("Jump host: [user@]host[:port], comma separated".into()); }
    let post = |path: &str, body: Value| answer(agent().post(format!("{url}/api/{path}")).header("Authorization", format!("Bearer {token}")).send_json(body));
    let new_group = new_group.trim();
    let group_id = if new_group.is_empty() {
        host.group.as_deref().and_then(|g| g.strip_prefix("srv-g")).and_then(|n| n.parse::<i64>().ok()).ok_or("Pick a group on the server")?
    } else {
        post("groups", json!({ "name": new_group, "color": "#56ccf2" }))?["id"].as_i64().ok_or("The server did not create the group")?
    };
    let made = post("hosts", json!({ "group_id": group_id, "label": host.label, "address": host.address, "user": host.user,
        "port": host.port, "jump": host.jump, "tags": host.tags, "notes": host.notes }))?;
    Ok(format!("srv-h{}", made["id"].as_i64().ok_or("The server did not create the host")?))
}

pub fn session() -> Result<String, String> {
    secrets::get(TOKEN).ok_or_else(|| "Sign in to the server again".into())
}

// the same rules as the server's validate.rs
fn word(s: &str, extra: &str) -> bool {
    !s.is_empty() && !s.starts_with('-') && s.len() <= 255 && s.chars().all(|c| c.is_alphanumeric() || "._-".contains(c) || extra.contains(c))
}
fn user_ok(s: &str) -> bool { s.is_empty() || word(s, "@\\$") }
fn jump_ok(s: &str) -> bool { s.is_empty() || s.split(',').all(|h| word(h, "@:[]") && !h.contains("@-")) }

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
            ..Default::default()
        });
        added += 1;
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
}
