// ChickenWing - terminal sessions: the system `ssh` (or a local shell) in a pseudo-terminal.
// SPDX-License-Identifier: GPL-3.0-or-later

use parking_lot::Mutex;
use portable_pty::{native_pty_system, Child, CommandBuilder, MasterPty, PtySize};
use serde::Serialize;
use std::collections::HashMap;
use std::io::{Read, Write};
use std::sync::Arc;
use tauri::{AppHandle, Emitter};

struct Session {
    writer: Box<dyn Write + Send>,
    master: Box<dyn MasterPty + Send>,
    child: Box<dyn Child + Send + Sync>,
}

#[derive(Default, Clone)]
pub struct Sessions(Arc<Mutex<HashMap<String, Session>>>);

#[derive(Serialize, Clone)]
struct DataEvent {
    id: String,
    data: Vec<u8>,
}

#[derive(Serialize, Clone)]
struct ExitEvent {
    id: String,
    code: Option<u32>,
}

impl Sessions {
    pub fn spawn(
        &self,
        app: AppHandle,
        program: &str,
        args: &[String],
        cols: u16,
        rows: u16,
        secret: Option<String>,
        env: &[(String, String)],
    ) -> Result<String, String> {
        let pty = native_pty_system();
        let pair = pty
            .openpty(PtySize { rows, cols, pixel_width: 0, pixel_height: 0 })
            .map_err(|e| e.to_string())?;
        let mut cmd = CommandBuilder::new(program);
        cmd.args(args);
        cmd.env("TERM", "xterm-256color");
        cmd.env("COLORTERM", "truecolor");
        for (k, v) in crate::child::clean_env() {
            match v { Some(v) => cmd.env(k, v), None => cmd.env_remove(k) };
        }
        for (k, v) in env { cmd.env(k, v); }
        if let Some(home) = dirs::home_dir() {
            cmd.cwd(home);
        }
        let child = pair.slave.spawn_command(cmd).map_err(|e| format!("{program}: {e}"))?;
        drop(pair.slave);
        let mut reader = pair.master.try_clone_reader().map_err(|e| e.to_string())?;
        let writer = pair.master.take_writer().map_err(|e| e.to_string())?;
        let id = crate::store::new_id();

        self.0.lock().insert(
            id.clone(),
            Session { writer, master: pair.master, child },
        );

        let sessions = self.clone();
        let sid = id.clone();
        std::thread::spawn(move || {
            let mut buf = [0u8; 16384];
            // Saved password: typed in at the first password prompt, once per session,
            // so a wrong password can never be retried into a lockout.
            let mut secret = secret;
            let mut tail = String::new();
            loop {
                match reader.read(&mut buf) {
                    Ok(0) | Err(_) => break,
                    Ok(n) => {
                        if secret.is_some() {
                            tail.push_str(&String::from_utf8_lossy(&buf[..n]).to_lowercase());
                            if tail.len() > 512 { tail = tail[tail.len() - 256..].to_string(); }
                            if is_password_prompt(&tail) {
                                if let Some(pw) = secret.take() {
                                    let _ = sessions.write(&sid, format!("{pw}\r").as_bytes());
                                }
                            }
                        }
                        let _ = app.emit("pty-data", DataEvent { id: sid.clone(), data: buf[..n].to_vec() });
                    }
                }
            }
            let code = sessions
                .0
                .lock()
                .get_mut(&sid)
                .and_then(|s| s.child.wait().ok())
                .map(|st| st.exit_code());
            sessions.0.lock().remove(&sid);
            let _ = app.emit("pty-exit", ExitEvent { id: sid, code });
        });
        Ok(id)
    }

    pub fn write(&self, id: &str, data: &[u8]) -> Result<(), String> {
        let mut map = self.0.lock();
        let s = map.get_mut(id).ok_or("session closed")?;
        s.writer.write_all(data).map_err(|e| e.to_string())?;
        s.writer.flush().map_err(|e| e.to_string())
    }

    pub fn resize(&self, id: &str, cols: u16, rows: u16) -> Result<(), String> {
        let map = self.0.lock();
        let s = map.get(id).ok_or("session closed")?;
        s.master
            .resize(PtySize { rows, cols, pixel_width: 0, pixel_height: 0 })
            .map_err(|e| e.to_string())
    }

    pub fn kill(&self, id: &str) -> Result<(), String> {
        if let Some(s) = self.0.lock().get_mut(id) {
            let _ = s.child.kill();
        }
        Ok(())
    }
}

/// "root@host's password: " / "Password: " / "Password for x@y: " at the end of the output.
pub fn is_password_prompt(tail: &str) -> bool {
    let t = tail.trim_end();
    t.ends_with(':') && t.rsplit('\n').next().is_some_and(|line| line.contains("password") && !line.contains("passphrase"))
}

#[cfg(test)]
mod tests {
    #[test]
    fn password_prompts() {
        assert!(super::is_password_prompt("root@10.0.0.1's password: "));
        assert!(super::is_password_prompt("banner\npassword: "));
        assert!(!super::is_password_prompt("enter passphrase for key '/x': "));
        assert!(!super::is_password_prompt("are you sure you want to continue connecting (yes/no)? "));
        assert!(!super::is_password_prompt("your password expires soon\n$ "));
    }
}
