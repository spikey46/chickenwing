// ChickenWing - questions of a background ssh or git (password, passphrase, unknown host key).
// Those have no terminal to ask in, so they run this program as SSH_ASKPASS / GIT_ASKPASS. The
// helper passes the question to the app over 127.0.0.1 and prints the answer.
// SPDX-License-Identifier: GPL-3.0-or-later

use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{Ipv4Addr, TcpListener, TcpStream};
use std::process::Command;
use std::sync::Arc;
use std::time::Duration;

/// "port:token" of the running app; its presence makes this program the helper (see main.rs).
pub const ENV: &str = "CHICKENWING_ASKPASS";

#[derive(Serialize, Deserialize, Default)]
#[serde(default)]
pub struct Question {
    token: String,
    pub prompt: String,
    /// SSH_ASKPASS_PROMPT: "confirm" = yes or no, "none" = only a message (touch your key).
    pub hint: String,
}

type Handler = Arc<dyn Fn(Question) -> Option<String> + Send + Sync>;

#[derive(Clone)]
pub struct Askpass {
    port: u16,
    handlers: Arc<Mutex<HashMap<String, Handler>>>,
}

/// Questions are answered for as long as this lives.
pub struct Ticket {
    env: String,
    token: String,
    handlers: Arc<Mutex<HashMap<String, Handler>>>,
}

impl Drop for Ticket {
    fn drop(&mut self) { self.handlers.lock().remove(&self.token); }
}

impl Ticket {
    /// Makes `cmd` (ssh, or git and the ssh it runs) ask here.
    pub fn apply(&self, cmd: &mut Command) -> Result<(), String> {
        let exe = crate::child::helper_exe()?;
        cmd.env(ENV, &self.env).env("SSH_ASKPASS", &exe).env("GIT_ASKPASS", &exe).env("SSH_ASKPASS_REQUIRE", "force");
        // an OpenSSH before 8.4 asks this way only when it sees a display
        if std::env::var_os("DISPLAY").is_none() { cmd.env("DISPLAY", ":0"); }
        Ok(())
    }
}

impl Askpass {
    pub fn new() -> Result<Askpass, String> {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).map_err(|e| e.to_string())?;
        let me = Askpass { port: listener.local_addr().map_err(|e| e.to_string())?.port(), handlers: Arc::default() };
        let handlers = me.handlers.clone();
        std::thread::Builder::new().name("askpass".into()).spawn(move || {
            for stream in listener.incoming().flatten() {
                let handlers = handlers.clone();
                std::thread::spawn(move || { let _ = serve(stream, &handlers); });
            }
        }).map_err(|e| e.to_string())?;
        Ok(me)
    }

    pub fn register(&self, handler: impl Fn(Question) -> Option<String> + Send + Sync + 'static) -> Ticket {
        let token = uuid::Uuid::new_v4().simple().to_string();
        self.handlers.lock().insert(token.clone(), Arc::new(handler));
        Ticket { env: format!("{}:{token}", self.port), token, handlers: self.handlers.clone() }
    }
}

fn serve(stream: TcpStream, handlers: &Mutex<HashMap<String, Handler>>) -> std::io::Result<()> {
    stream.set_read_timeout(Some(Duration::from_secs(5)))?;
    let mut line = String::new();
    BufReader::new((&stream).take(64 * 1024)).read_line(&mut line)?;
    let q: Question = serde_json::from_str(&line)?;
    let handler = handlers.lock().get(&q.token).cloned();
    let answer = handler.and_then(|h| h(q));
    (&stream).write_all(format!("{}\n", serde_json::to_string(&answer)?).as_bytes())
}

/// The helper: the question is the first argument, the answer goes to stdout.
pub fn helper(args: &[String]) -> i32 {
    let ask = || -> Option<String> {
        let env = std::env::var(ENV).ok()?;
        let (port, token) = env.split_once(':')?;
        let mut s = TcpStream::connect((Ipv4Addr::LOCALHOST, port.parse().ok()?)).ok()?;
        let q = Question { token: token.into(), prompt: args.first().cloned().unwrap_or_default(), hint: std::env::var("SSH_ASKPASS_PROMPT").unwrap_or_default() };
        s.write_all(format!("{}\n", serde_json::to_string(&q).ok()?).as_bytes()).ok()?;
        let mut line = String::new();
        BufReader::new(s).read_line(&mut line).ok()?;
        serde_json::from_str(&line).ok()?
    };
    match ask() {
        Some(a) => { println!("{a}"); 0 }
        None => 1,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_registered_session_gets_an_answer() {
        let a = Askpass::new().unwrap();
        let t = a.register(|q| (q.prompt == "Password:").then(|| "egg".to_string()));
        let ask = |token: &str, prompt: &str| {
            let mut s = TcpStream::connect((Ipv4Addr::LOCALHOST, a.port)).unwrap();
            s.write_all(format!("{}\n", serde_json::json!({ "token": token, "prompt": prompt })).as_bytes()).unwrap();
            let mut l = String::new();
            BufReader::new(s).read_line(&mut l).unwrap();
            serde_json::from_str::<Option<String>>(&l).unwrap()
        };
        assert_eq!(ask(&t.token, "Password:").as_deref(), Some("egg"));
        assert_eq!(ask(&t.token, "Other:"), None);
        assert_eq!(ask("guess", "Password:"), None);
        let token = t.token.clone();
        drop(t);
        assert_eq!(ask(&token, "Password:"), None);
    }
}
