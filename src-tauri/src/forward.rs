// ChickenWing - port forwarding without a terminal: one background `ssh -N` per forwarding,
// started and stopped from the app and ended with it.
// SPDX-License-Identifier: GPL-3.0-or-later

use crate::askpass::Ticket;
use crate::store::Forward;
use parking_lot::Mutex;
use serde::Serialize;
use std::collections::HashMap;
use std::io::{BufRead, BufReader};
use std::process::{Child, Command, Stdio};
use std::sync::Arc;

#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct Status {
    pub id: String,
    /// "starting", "on" or "failed"
    pub state: &'static str,
    pub error: String,
}

struct Run {
    /// Tells a restarted forwarding from the one before it.
    run: String,
    child: Option<Child>,
    state: &'static str,
    error: String,
    _ticket: Option<Ticket>,
}

type Changed = Arc<dyn Fn() + Send + Sync>;

#[derive(Default, Clone)]
pub struct Forwards(Arc<Mutex<HashMap<String, Run>>>);

/// `-L 127.0.0.1:8080:db.lan:5432`, `-R …` or `-D …`, checked field by field.
pub fn args(f: &Forward) -> Result<Vec<String>, String> {
    let host = |s: &str, what: &str| {
        let bare = s.trim().trim_matches(['[', ']']);
        if !(bare == "*" || crate::server::word(bare, ":")) { return Err(format!("{what}: a host name or an IP address")); }
        Ok(if bare.contains(':') { format!("[{bare}]") } else { bare.to_string() })
    };
    if f.port == 0 { return Err("Port: 1-65535".into()); }
    let bind = if f.bind.trim().is_empty() { "127.0.0.1".into() } else { host(&f.bind, "Listen address")? };
    let listen = format!("{bind}:{}", f.port);
    let target = || {
        if f.target_port == 0 { return Err("Target port: 1-65535".to_string()); }
        Ok(format!("{}:{}", host(if f.target_host.trim().is_empty() { "127.0.0.1" } else { &f.target_host }, "Target")?, f.target_port))
    };
    Ok(match f.kind.as_str() {
        "local" => vec!["-L".into(), format!("{listen}:{}", target()?)],
        "remote" => vec!["-R".into(), format!("{listen}:{}", target()?)],
        "dynamic" => vec!["-D".into(), listen],
        k => return Err(format!("unknown kind of forwarding {k}")),
    })
}

/// Options in front of the host's own. `-v` because nothing else tells when the forwarding is up.
pub fn options() -> Vec<String> {
    ["-N", "-T", "-v", "-o", "ExitOnForwardFailure=yes", "-o", "ServerAliveInterval=30", "-o", "ServerAliveCountMax=3",
     "-o", "ControlMaster=no", "-o", "ControlPath=none", "-o", "RemoteCommand=none"].map(String::from).to_vec()
}

impl Forwards {
    pub fn start(&self, id: &str, kind: &str, mut cmd: Command, ticket: Option<Ticket>, changed: impl Fn() + Send + Sync + 'static) -> Result<(), String> {
        self.stop(id);
        let mut child = cmd.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::piped()).spawn().map_err(|e| format!("ssh: {e}"))?;
        let err = child.stderr.take().ok_or("ssh: no output")?;
        let run = crate::store::new_id();
        self.0.lock().insert(id.into(), Run { run: run.clone(), child: Some(child), state: "starting", error: String::new(), _ticket: ticket });
        let changed: Changed = Arc::new(changed);
        changed();
        let (me, id, up) = (self.clone(), id.to_string(), if kind == "remote" { "remote forward success" } else { "Entering interactive session" });
        std::thread::Builder::new().name("forward".into()).spawn(move || {
            let mut said: Vec<String> = Vec::new();
            let mut lines = BufReader::new(err);
            let mut raw = Vec::new();
            while matches!(lines.read_until(b'\n', &mut raw), Ok(n) if n > 0) {
                let line = String::from_utf8_lossy(&raw).trim().to_string();
                raw.clear();
                if line.starts_with("debug") {
                    if line.contains(up) { me.set(&id, &run, "on", String::new()); changed(); }
                } else if !line.is_empty() && !line.starts_with("OpenSSH_") && !line.starts_with("Authenticated to ") && !line.starts_with("Transferred:") && !line.starts_with("Bytes per second:") {
                    said.push(line);
                    if said.len() > 6 { said.remove(0); }
                }
            }
            // ended by itself; a stopped one is not in the list any more
            let child = me.0.lock().get_mut(&id).filter(|r| r.run == run).and_then(|r| r.child.take());
            if let Some(mut c) = child {
                let _ = c.wait();
                me.set(&id, &run, "failed", if said.is_empty() { "ssh ended".into() } else { said.join("\n") });
                changed();
            }
        }).map_err(|e| e.to_string())?;
        Ok(())
    }

    fn set(&self, id: &str, run: &str, state: &'static str, error: String) {
        if let Some(r) = self.0.lock().get_mut(id).filter(|r| r.run == run) {
            r.state = state;
            r.error = error;
        }
    }

    pub fn stop(&self, id: &str) {
        let run = self.0.lock().remove(id);
        if let Some(mut c) = run.and_then(|r| r.child) {
            let _ = c.kill();
            let _ = c.wait();
        }
    }

    pub fn stop_all(&self) {
        let ids: Vec<String> = self.0.lock().keys().cloned().collect();
        for id in ids { self.stop(&id); }
    }

    pub fn status(&self) -> Vec<Status> {
        self.0.lock().iter().map(|(id, r)| Status { id: id.clone(), state: r.state, error: r.error.clone() }).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn arguments_are_built_and_checked() {
        let f = Forward { kind: "local".into(), port: 8080, target_host: "db.lan".into(), target_port: 5432, ..Default::default() };
        assert_eq!(args(&f).unwrap(), ["-L", "127.0.0.1:8080:db.lan:5432"]);
        assert_eq!(args(&Forward { kind: "remote".into(), bind: "*".into(), target_host: "::1".into(), ..f.clone() }).unwrap(), ["-R", "*:8080:[::1]:5432"]);
        assert_eq!(args(&Forward { kind: "dynamic".into(), bind: "::1".into(), target_port: 0, ..f.clone() }).unwrap(), ["-D", "[::1]:8080"]);
        assert!(args(&Forward { target_host: "a b".into(), ..f.clone() }).is_err());
        assert!(args(&Forward { target_port: 0, ..f.clone() }).is_err());
        assert!(args(&Forward { port: 0, ..f }).is_err());
    }

    #[cfg(unix)]
    #[test]
    fn it_says_when_it_is_up_and_why_it_ended() {
        let wait = |f: &Forwards, want: &str| (0..500).any(|_| { std::thread::sleep(std::time::Duration::from_millis(10)); f.status().first().is_some_and(|s| s.state == want) });
        let sh = |script: &str| { let mut c = Command::new("sh"); c.args(["-c", script]); c };
        let f = Forwards::default();
        f.start("a", "local", sh("echo 'debug1: Entering interactive session.' >&2; exec sleep 60"), None, || {}).unwrap();
        assert!(wait(&f, "on"));
        f.stop("a");
        assert_eq!(f.status(), vec![]);
        f.start("a", "remote", sh("echo 'debug1: x' >&2; echo 'bind: Address already in use' >&2; exit 255"), None, || {}).unwrap();
        assert!(wait(&f, "failed"));
        assert_eq!(f.status()[0].error, "bind: Address already in use");
    }
}
