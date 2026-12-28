// ChickenWing - hosts out to OpenSSH: a file of our own, ~/.ssh/chickenwing.conf, and one
// `Include` line for it at the top of ~/.ssh/config. Nothing else in that file is touched.
// SPDX-License-Identifier: GPL-3.0-or-later

use crate::store::{self, Host, Store};
use serde::Serialize;
use std::collections::HashSet;
use std::fs;
use std::path::Path;

const FILE: &str = "chickenwing.conf";
const HEAD: &str = "# Written by ChickenWing (Export to ~/.ssh/config). Changes made here are lost at the next export.\n";

#[derive(Serialize, Debug, PartialEq, Default)]
pub struct Exported {
    pub hosts: usize,
    /// "name: why" for every host left out.
    pub skipped: Vec<String>,
    pub path: String,
}

/// Every name and pattern in `Host` lines that is a plain alias, in lower case.
fn aliases(text: &str) -> HashSet<String> {
    text.lines().filter_map(|l| {
        let (k, v) = l.trim().split_once(|c: char| c.is_whitespace() || c == '=')?;
        k.eq_ignore_ascii_case("host").then(|| v.trim_start_matches([' ', '=']).split_whitespace().map(|n| n.trim_matches('"').to_lowercase()).collect::<Vec<_>>())
    }).flatten().filter(|n| !n.contains(['*', '?', '!'])).collect()
}

fn alias(label: &str) -> String {
    let s: String = label.trim().chars().map(|c| if c.is_alphanumeric() || "._-".contains(c) { c } else { '-' }).collect();
    s.trim_matches('-').to_string()
}

/// A value for one config line; None when it cannot be written safely.
fn value(v: &str) -> Option<String> {
    if v.chars().any(|c| c.is_control() || c == '"') { return None; }
    Some(if v.contains([' ', '#']) { format!("\"{v}\"") } else { v.to_string() })
}

/// The extra ssh arguments as config lines; Err = something that has no line of its own.
fn options(args: &[String]) -> Result<Vec<(String, String)>, String> {
    let mut out = Vec::new();
    let mut it = args.iter();
    while let Some(a) = it.next() {
        let (flag, joined) = if a.len() > 2 && a.starts_with('-') && a.is_char_boundary(2) { a.split_at(2) } else { (a.as_str(), "") };
        let mut arg = || if joined.is_empty() { it.next().cloned().ok_or(format!("{flag} has no value")) } else { Ok(joined.to_string()) };
        let kv = |k: &str, v: &str| (k.to_string(), v.to_string());
        match flag {
            "-o" => {
                let o = arg()?;
                let (k, v) = o.split_once(['=', ' ']).ok_or(format!("-o {o}"))?;
                if k.is_empty() || !k.chars().all(|c| c.is_ascii_alphanumeric()) { return Err(format!("-o {o}")); }
                out.push(kv(k, v.trim()));
            }
            "-J" => out.push(kv("ProxyJump", &arg()?)),
            "-i" => out.push(kv("IdentityFile", &arg()?)),
            "-l" => out.push(kv("User", &arg()?)),
            "-p" => out.push(kv("Port", &arg()?)),
            "-D" => out.push(kv("DynamicForward", &arg()?)),
            "-A" if joined.is_empty() => out.push(kv("ForwardAgent", "yes")),
            "-C" if joined.is_empty() => out.push(kv("Compression", "yes")),
            "-X" if joined.is_empty() => out.push(kv("ForwardX11", "yes")),
            "-Y" if joined.is_empty() => { out.push(kv("ForwardX11", "yes")); out.push(kv("ForwardX11Trusted", "yes")); }
            "-4" if joined.is_empty() => out.push(kv("AddressFamily", "inet")),
            "-6" if joined.is_empty() => out.push(kv("AddressFamily", "inet6")),
            _ => return Err(format!("the argument {a}")),
        }
    }
    Ok(out)
}

fn block(name: &str, h: &Host) -> Result<String, String> {
    let mut lines = vec![("HostName".to_string(), h.address.clone())];
    if !h.user.is_empty() { lines.push(("User".into(), h.user.clone())); }
    if let Some(p) = h.port { lines.push(("Port".into(), p.to_string())); }
    if !h.identity.is_empty() { lines.push(("IdentityFile".into(), h.identity.clone())); }
    if !h.jump.is_empty() { lines.push(("ProxyJump".into(), h.jump.clone())); }
    lines.extend(options(&h.extra_args)?);
    let mut s = format!("\nHost {name}\n");
    for (k, v) in lines { s += &format!("    {k} {}\n", value(&v).ok_or(format!("its {k} has characters a config cannot hold"))?); }
    Ok(s)
}

/// The text of our file. `existing` = aliases already in the user's own config: they win.
fn render(s: &Store, existing: &HashSet<String>) -> (String, Exported) {
    let mut out = Exported::default();
    let mut text = HEAD.to_string();
    let mut taken = existing.clone();
    // a saved password cannot be used from a config: without it the keys stay allowed
    let mut logins = s.logins.clone();
    for l in &mut logins { l.has_password = false; }
    for own in &s.hosts {
        let (h, _) = store::resolve_full(own, &s.groups, &logins);
        let mut skip = |why: &str| out.skipped.push(format!("{}: {why}", own.label));
        let base = alias(&own.label);
        if existing.contains(&h.address.to_lowercase()) { skip("already in ~/.ssh/config"); continue; }
        if existing.contains(&base.to_lowercase()) { skip("this name is already in ~/.ssh/config"); continue; }
        if h.vpn.is_some() { skip("its VPN runs only inside ChickenWing"); continue; }
        if h.extra_args.iter().any(|a| a.starts_with("-F")) { skip("comes from another config file"); continue; }
        if base.is_empty() { skip("no usable name"); continue; }
        let name = (1..).map(|n| if n == 1 { base.clone() } else { format!("{base}-{n}") }).find(|n| !taken.contains(&n.to_lowercase())).unwrap_or(base);
        match block(&name, &h) {
            Ok(b) => { taken.insert(name.to_lowercase()); text += &b; out.hosts += 1; }
            Err(why) => skip(&format!("cannot be written: {why}")),
        }
    }
    (text, out)
}

fn write_private(path: &Path, text: &str) -> Result<(), String> {
    let err = |e: std::io::Error| format!("{}: {e}", path.display());
    let tmp = path.with_extension("cw-tmp");
    let _ = fs::remove_file(&tmp);
    let mut o = fs::OpenOptions::new();
    o.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut o, 0o600);
    std::io::Write::write_all(&mut o.open(&tmp).map_err(err)?, text.as_bytes()).map_err(err)?;
    fs::rename(&tmp, path).map_err(err)
}

/// Writes the hosts into `dir` (~/.ssh) and makes its `config` read them.
pub fn export(s: &Store, dir: &Path) -> Result<Exported, String> {
    if !dir.exists() {
        fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
        #[cfg(unix)]
        let _ = fs::set_permissions(dir, std::os::unix::fs::PermissionsExt::from_mode(0o700));
    }
    let main = dir.join("config");
    let old = match fs::read_to_string(&main) {
        Ok(t) => t,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => String::new(),
        Err(e) => return Err(format!("{}: {e}", main.display())),
    };
    let (text, mut out) = render(s, &aliases(&old));
    let ours = dir.join(FILE);
    write_private(&ours, &text)?;
    out.path = ours.display().to_string();
    let included = old.lines().any(|l| {
        let mut w = l.split_whitespace();
        w.next().is_some_and(|k| k.eq_ignore_ascii_case("include")) && w.any(|f| f.trim_matches('"').rsplit(['/', '\\']).next() == Some(FILE))
    });
    if !included {
        // at the top: below a Host line it would only count for that host
        if !old.is_empty() { fs::copy(&main, dir.join("config.before-chickenwing")).map_err(|e| e.to_string())?; }
        // a config that is a link (dotfiles) stays one
        let real = main.canonicalize().unwrap_or(main);
        let text = format!("# Hosts exported from ChickenWing\nInclude {FILE}\n\n{old}");
        if real.exists() { fs::write(&real, text).map_err(|e| format!("{}: {e}", real.display()))?; } else { write_private(&real, &text)?; }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::{Group, Login};

    fn host(label: &str, address: &str) -> Host { Host { id: label.into(), label: label.into(), address: address.into(), ..Default::default() } }

    fn sample() -> Store {
        let mut s = Store { version: 2, ..Default::default() };
        s.logins.push(Login { id: "L".into(), user: "root".into(), has_password: true, ..Default::default() });
        s.groups.push(Group { id: "g".into(), jump: "ops@bastion:2222".into(), login: Some("L".into()), ..Default::default() });
        s.hosts.push(Host { group: Some("g".into()), port: Some(2200), identity: "~/my keys/id".into(), extra_args: vec!["-A".into(), "-o".into(), "ServerAliveInterval=30".into()], ..host("Web 01", "10.0.0.5") });
        s.hosts.push(host("web-01", "10.0.0.6"));
        s.hosts.push(host("known", "known"));
        s.hosts.push(host("Known", "10.0.0.9"));
        s.hosts.push(Host { vpn: Some("v".into()), ..host("behind", "10.8.0.1") });
        s.hosts.push(Host { user: "a\n  ProxyCommand id".into(), ..host("evil", "10.0.0.7") });
        s.hosts.push(Host { extra_args: vec!["-W".into(), "x:1".into()], ..host("odd", "10.0.0.8") });
        s
    }

    #[test]
    fn hosts_become_blocks_and_the_users_own_win() {
        let (text, out) = render(&sample(), &aliases("Host *\n User x\nHost = known other\n"));
        assert_eq!(out.hosts, 2);
        assert!(text.contains("\nHost Web-01\n    HostName 10.0.0.5\n    User root\n    Port 2200\n    IdentityFile \"~/my keys/id\"\n    ProxyJump ops@bastion:2222\n    ForwardAgent yes\n    ServerAliveInterval 30\n"), "{text}");
        assert!(text.contains("\nHost web-01-2\n    HostName 10.0.0.6\n"), "{text}");
        assert!(!text.contains("ProxyCommand") && !text.contains("Pubkey"));
        assert_eq!(out.skipped.len(), 5, "{:?}", out.skipped);
    }

    #[test]
    fn the_config_gets_one_include_and_keeps_the_rest() {
        let dir = std::env::temp_dir().join(format!("cw-ssh-{}", store::new_id()));
        let first = export(&sample(), &dir).unwrap(); // no ~/.ssh yet
        assert_eq!(first.hosts, 4);
        assert_eq!(fs::read_to_string(dir.join("config")).unwrap(), "# Hosts exported from ChickenWing\nInclude chickenwing.conf\n\n");
        let mine = "Host known\n  HostName 1.2.3.4\n";
        fs::write(dir.join("config"), mine).unwrap();
        assert_eq!(export(&sample(), &dir).unwrap().hosts, 2);
        export(&sample(), &dir).unwrap();
        let text = fs::read_to_string(dir.join("config")).unwrap();
        assert!(text.ends_with(mine) && text.matches("Include").count() == 1);
        assert_eq!(fs::read_to_string(dir.join("config.before-chickenwing")).unwrap(), mine);
        // OpenSSH itself reads it the way it was meant
        #[cfg(unix)]
        {
            fs::write(dir.join("test"), format!("Include {}/{FILE}\n", dir.display())).unwrap();
            let o = std::process::Command::new("ssh").args(["-G", "-F"]).arg(dir.join("test")).arg("Web-01").output().unwrap();
            let t = String::from_utf8_lossy(&o.stdout).into_owned();
            for want in ["hostname 10.0.0.5\n", "user root\n", "port 2200\n", "proxyjump ops@bastion:2222\n", "/my keys/id\n"] { assert!(t.contains(want), "{want} {t}"); }
        }
        fs::remove_dir_all(dir).unwrap();
    }
}
