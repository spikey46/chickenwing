// ChickenWing - a friendly SSH host manager on top of your system OpenSSH.
// SPDX-License-Identifier: GPL-3.0-or-later

mod askpass;
mod child;
mod forward;
mod pty;
mod secrets;
mod server;
mod sftp;
mod sshconfig;
mod store;
mod sync;
mod wg;

use forward::Forwards;
use parking_lot::Mutex;
use pty::Sessions;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::{Arc, mpsc};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use store::Store;
use tauri::{AppHandle, Emitter, Manager, State};

pub use askpass::{ENV as ASKPASS_ENV, helper as askpass_helper};

/// The WireGuard tunnels of this run; None when the app could not open its local listener.
type Vpns = Option<wg::Vpns>;

/// `wg-pipe` mode of the program (see main.rs).
pub fn wg_pipe(args: &[String]) -> i32 {
    wg::pipe(args)
}

/// `wg-jump` mode of the program (see main.rs).
pub fn wg_jump(args: &[String]) -> i32 {
    wg::jump(args)
}

/// Slow work off the threads that serve the window.
async fn blocking<T: Send + 'static>(f: impl FnOnce() -> Result<T, String> + Send + 'static) -> Result<T, String> {
    tauri::async_runtime::spawn_blocking(f).await.map_err(|e| e.to_string())?
}

fn wg_secret(id: &str) -> String {
    format!("wg-{id}")
}

#[tauri::command]
fn load_store() -> Result<Store, String> {
    store::load()
}

#[tauri::command]
fn save_store(store: Store) -> Result<Store, String> {
    let s = store.keep_shared(&store::load()?);
    store::save(&s)?;
    Ok(s)
}

#[derive(serde::Serialize)]
struct Synced {
    store: Store,
    hosts: usize,
    refused: usize,
}

fn synced(link: store::ServerLink) -> Result<Synced, String> {
    let shared = server::fetch(&link)?;
    let mut s = store::load()?; // after the request: saves made meanwhile are kept
    s.server = Some(link);
    let (hosts, refused) = server::apply(&mut s, shared);
    store::save(&s)?;
    Ok(Synced { store: s, hosts, refused })
}

#[tauri::command(async)]
fn server_connect(url: String, email: String, password: String, code: String) -> Result<Synced, String> {
    synced(server::login(&url, &email, &password, &code)?)
}

#[tauri::command(async)]
fn server_sync() -> Result<Synced, String> {
    synced(store::load()?.server.ok_or("No server is set up")?)
}

#[tauri::command(async)]
fn server_add_host(host: store::Host, new_group: String) -> Result<Synced, String> {
    let link = store::load()?.server.ok_or("No server is set up")?;
    let id = server::add_host(&link.url, &server::session()?, &host, &new_group)?;
    // it exists on the server from here on: say so, or a retry would add it twice
    let mut done = synced(link).map_err(|e| format!("Added on the server, but syncing failed: {e}"))?;
    // the login and the VPN are picked on this computer: the server does not hold them
    if let Some(h) = done.store.hosts.iter_mut().find(|h| h.id == id).filter(|_| host.login.is_some() || host.vpn.is_some()) {
        h.login = host.login;
        h.vpn = host.vpn;
        store::save(&done.store)?;
    }
    Ok(done)
}

/// Changes a shared host on the server; the login and the VPN picked for it stay here.
#[tauri::command(async)]
fn server_update_host(host: store::Host) -> Result<Synced, String> {
    let link = store::load()?.server.ok_or("No server is set up")?;
    server::update_host(&link.url, &server::session()?, &host)?;
    let mut done = synced(link).map_err(|e| format!("Saved on the server, but syncing failed: {e}"))?;
    if let Some(h) = done.store.hosts.iter_mut().find(|h| h.id == host.id) {
        h.login = host.login;
        h.vpn = host.vpn;
        store::save(&done.store)?;
    }
    Ok(done)
}

#[tauri::command(async)]
fn server_delete_host(id: String) -> Result<Synced, String> {
    let link = store::load()?.server.ok_or("No server is set up")?;
    server::delete_host(&link.url, &server::session()?, &id)?;
    synced(link).map_err(|e| format!("Deleted on the server, but syncing failed: {e}"))
}

/// Signs out and removes the shared hosts from this computer.
#[tauri::command(async)]
fn server_disconnect() -> Result<Store, String> {
    let mut s = store::load()?;
    if let Some(link) = s.server.take() {
        server::logout(&link);
    }
    server::apply(&mut s, Default::default());
    store::save(&s)?;
    Ok(s)
}

/// Hosts found in an import file, marked when they are already there; nothing is saved yet.
/// `kind` = "ssh" (path None = ~/.ssh/config) or "csv".
#[tauri::command]
fn preview_import(kind: String, path: Option<String>) -> Result<Vec<store::Candidate>, String> {
    let mut list = match kind.as_str() {
        "ssh" => store::parse_ssh_config(path.as_deref())?,
        "csv" => store::parse_csv(path.as_deref().ok_or("no file")?)?,
        _ => return Err(format!("unknown import kind {kind}")),
    };
    store::load()?.mark_existing(&mut list);
    Ok(list)
}

/// Adds the hosts picked in the import preview.
#[tauri::command]
fn apply_import(hosts: Vec<store::Candidate>) -> Result<(Store, usize), String> {
    let mut s = store::load()?;
    let n = s.add_candidates(hosts);
    store::save(&s)?;
    Ok((s, n))
}

/// Groups, hosts and logins as one JSON file. Passwords are not in it: they stay in the OS keyring.
#[tauri::command]
fn export_backup(path: String) -> Result<(usize, usize), String> {
    let s = store::load()?;
    s.export_backup(&path)?;
    Ok((s.hosts.len(), s.logins.len()))
}

/// Writes the hosts for the plain `ssh` command: ~/.ssh/chickenwing.conf, included from ~/.ssh/config.
#[tauri::command]
fn export_ssh_config() -> Result<sshconfig::Exported, String> {
    sshconfig::export(&store::load()?, &dirs::home_dir().ok_or("no home")?.join(".ssh"))
}

#[tauri::command]
fn import_backup(path: String) -> Result<(Store, usize, usize), String> {
    let mut s = store::load()?;
    let (n, new_logins) = s.import_backup(&path)?;
    // a backup carries no passwords: a new login has one only if this keyring already holds it
    for l in s.logins.iter_mut().filter(|l| new_logins.contains(&l.id)) {
        l.has_password = secrets::get(&l.id).is_some();
    }
    store::save(&s)?;
    Ok((s, n, new_logins.len()))
}

/// The command line that will be run for a host, shown in the UI before connecting.
#[tauri::command]
fn ssh_command(host: store::Host, groups: Vec<store::Group>, logins: Vec<store::Login>) -> String {
    let (h, pw) = store::resolve_full(&host, &groups, &logins);
    let mut v = vec!["ssh".to_string()];
    v.extend(store::ssh_args(&h));
    let mut s = v.join(" ");
    if let Some(id) = pw {
        let name = logins.iter().find(|l| l.id == id).map(|l| l.name.as_str()).unwrap_or("?");
        s.push_str(&format!("   # password from login \"{name}\""));
    }
    if let Some(id) = &h.vpn {
        let name = store::load().ok().and_then(|s| s.vpns.into_iter().find(|v| &v.id == id)).map(|v| v.name).unwrap_or("?".into());
        s.push_str(&format!("   # through VPN \"{name}\""));
    }
    s
}

/// Adds a WireGuard VPN from a config file. The config, with its keys, goes to the OS keyring.
#[tauri::command]
fn wg_import(path: String) -> Result<Store, String> {
    let text = std::fs::read_to_string(&path).map_err(|e| format!("{path}: {e}"))?;
    let cfg = wg::Config::parse(&text)?;
    let id = store::new_id();
    secrets::set_long(&wg_secret(&id), &cfg.to_text()).map_err(|e| format!("Keyring: {e}"))?;
    let name = std::path::Path::new(&path).file_stem().map(|n| n.to_string_lossy().into_owned()).unwrap_or("VPN".into());
    let mut s = store::load()?;
    s.vpns.push(store::Vpn { id, name, endpoint: cfg.endpoint_text(), address: cfg.address_text(), off: false });
    store::save(&s)?;
    Ok(s)
}

/// The VPNs that are running now.
#[tauri::command]
fn wg_status(vpns: State<'_, Vpns>) -> Vec<wg::Status> {
    vpns.inner().as_ref().map(|v| v.status()).unwrap_or_default()
}

/// Closes a VPN's tunnel, and with it the sessions that go through it.
#[tauri::command]
fn wg_disconnect(vpns: State<'_, Vpns>, id: String) {
    if let Some(v) = vpns.inner() { v.stop(&id); }
}

/// Removes a VPN, its keys, and the pick of it on groups and hosts.
#[tauri::command]
fn wg_delete(vpns: State<'_, Vpns>, id: String) -> Result<Store, String> {
    if let Some(v) = vpns.inner() { v.stop(&id); }
    secrets::delete_long(&wg_secret(&id))?;
    let mut s = store::load()?;
    s.vpns.retain(|v| v.id != id);
    s.drop_dangling();
    store::save(&s)?;
    Ok(s)
}

/// What it takes to run ssh for a host.
struct Ready {
    /// The options of the VPN, then the host's own, then its address.
    args: Vec<String>,
    env: Vec<(String, String)>,
    /// The saved password.
    secret: Option<String>,
}

fn prepare(vpns: &Vpns, host: &store::Host, groups: &[store::Group], logins: &[store::Login]) -> Result<Ready, String> {
    let (mut h, pw) = store::resolve_full(host, groups, logins);
    let (mut args, mut env) = (Vec::new(), Vec::new());
    if h.vpn.is_some() && store::load()?.vpn_off(h.vpn.as_deref()) { h.vpn = None; }
    if let Some(id) = &h.vpn {
        let vpns = vpns.as_ref().ok_or("The VPN could not start on this computer")?;
        args = wg::proxy_args(id, &h.jump)?;
        env.push((wg::ENV.to_string(), vpns.env().to_string()));
        // ssh takes a ProxyCommand or -J, not both: the ProxyCommand goes through the jump hosts
        if !std::mem::take(&mut h.jump).is_empty() {
            let mut a = h.extra_args.iter();
            while let Some(x) = a.next() {
                let file = if x == "-F" { a.next().cloned() } else { x.strip_prefix("-F").map(String::from) };
                if let Some(f) = file { env.push((wg::CONFIG_ENV.to_string(), f)); }
            }
        }
    }
    args.extend(store::ssh_args(&h));
    Ok(Ready { args, env, secret: pw.and_then(|id| secrets::get(&id)) })
}

/// Questions of background programs that wait for an answer in the window.
#[derive(Default)]
struct Asks(Mutex<HashMap<String, mpsc::Sender<Option<String>>>>);

#[derive(serde::Serialize, Clone)]
struct Ask { id: String, title: String, prompt: String, hint: String }

fn ask_window(app: &AppHandle, title: &str, q: askpass::Question) -> Option<String> {
    let ask = Ask { id: store::new_id(), title: title.into(), prompt: q.prompt, hint: q.hint };
    if ask.hint == "none" { // only a message, e.g. "touch your security key"
        let _ = app.emit("ask-note", ask);
        return None;
    }
    let (tx, rx) = mpsc::channel();
    let asks = app.state::<Asks>();
    asks.0.lock().insert(ask.id.clone(), tx);
    let _ = app.emit("ask", ask.clone());
    let answer = rx.recv_timeout(Duration::from_secs(180)).ok().flatten();
    asks.0.lock().remove(&ask.id);
    let _ = app.emit("ask-done", ask.id);
    answer
}

#[tauri::command]
fn answer_ask(asks: State<'_, Asks>, id: String, answer: Option<String>) {
    if let Some(tx) = asks.0.lock().remove(&id) { let _ = tx.send(answer); }
}

type Asker = Option<askpass::Askpass>;

/// An ssh without a terminal: the saved password answers the first password prompt, as in a
/// tab; everything else is asked in the window.
fn background_ssh(app: &AppHandle, title: &str, ready: Ready, options: Vec<String>) -> Result<(std::process::Command, askpass::Ticket), String> {
    let secret = Mutex::new(ready.secret);
    let (window, title) = (app.clone(), title.to_string());
    let ticket = app.state::<Asker>().inner().as_ref().ok_or("ssh has no way to ask questions on this computer")?.register(move |q| {
        if pty::is_password_prompt(&q.prompt.to_lowercase()) {
            if let Some(pw) = secret.lock().take() { return Some(pw); }
        }
        ask_window(&window, &title, q)
    });
    let mut cmd = child::background("ssh");
    if let Some(home) = dirs::home_dir() { cmd.current_dir(home); }
    cmd.args(options).args(ready.args).envs(ready.env);
    ticket.apply(&mut cmd)?;
    Ok((cmd, ticket))
}

// ---- files (SFTP)

struct FileSession { client: sftp::Client, child: Mutex<std::process::Child>, _ticket: askpass::Ticket }

impl Drop for FileSession {
    fn drop(&mut self) {
        let mut c = self.child.lock();
        let _ = c.kill();
        let _ = c.wait();
    }
}

#[derive(Default)]
struct Files { sessions: Mutex<HashMap<String, Arc<FileSession>>>, transfers: Mutex<HashMap<String, Arc<AtomicBool>>> }

impl Files {
    fn get(&self, id: &str) -> Result<Arc<FileSession>, String> { self.sessions.lock().get(id).cloned().ok_or("The connection is closed".into()) }
}

/// Opens an SFTP connection; returns its id and the home folder.
#[tauri::command]
async fn sftp_open(app: AppHandle, host: store::Host, groups: Vec<store::Group>, logins: Vec<store::Login>) -> Result<(String, String), String> {
    blocking(move || {
        let ready = prepare(app.state::<Vpns>().inner(), &host, &groups, &logins)?;
        let options = ["-s", "-o", "ClearAllForwardings=yes", "-o", "ForwardX11=no", "-o", "RemoteCommand=none", "-o", "RequestTTY=no", "-o", "ServerAliveInterval=30"];
        let (mut cmd, ticket) = background_ssh(&app, &host.label, ready, options.map(String::from).to_vec())?;
        use std::process::Stdio;
        let mut child = cmd.arg("sftp").stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().map_err(|e| format!("ssh: {e}"))?;
        let (Some(out), Some(input), Some(mut err)) = (child.stdout.take(), child.stdin.take(), child.stderr.take()) else { return Err("ssh: no pipes".into()) };
        // read to the end always, or ssh could stop on a full pipe
        let said = std::thread::spawn(move || {
            let (mut tail, mut buf) = (Vec::new(), [0u8; 4096]);
            while let Ok(n) = std::io::Read::read(&mut err, &mut buf) {
                if n == 0 { break; }
                tail.extend_from_slice(&buf[..n]);
                if tail.len() > 8192 { tail.drain(..tail.len() - 4096); }
            }
            String::from_utf8_lossy(&tail).trim().to_string()
        });
        let client = match sftp::Client::start(out, input) {
            Ok(c) => c,
            Err(e) => {
                let _ = child.kill();
                let _ = child.wait();
                let said = said.join().unwrap_or_default();
                return Err(if said.is_empty() { e } else { said });
            }
        };
        let s = FileSession { client, child: Mutex::new(child), _ticket: ticket };
        let home = s.client.real(".")?;
        let id = store::new_id();
        app.state::<Files>().sessions.lock().insert(id.clone(), Arc::new(s));
        Ok((id, home))
    }).await
}

#[tauri::command]
async fn sftp_close(app: AppHandle, id: String) -> Result<(), String> {
    blocking(move || { let s = app.state::<Files>().sessions.lock().remove(&id); drop(s); Ok(()) }).await
}

/// The full path, and what is in it.
#[tauri::command]
async fn sftp_list(app: AppHandle, id: String, path: String) -> Result<(String, Vec<sftp::Entry>), String> {
    blocking(move || { let s = app.state::<Files>().get(&id)?; let p = s.client.real(&path)?; let l = s.client.list(&p)?; Ok((p, l)) }).await
}

#[tauri::command]
async fn sftp_mkdir(app: AppHandle, id: String, path: String) -> Result<(), String> {
    blocking(move || app.state::<Files>().get(&id)?.client.mkdir(&path)).await
}

#[tauri::command]
async fn sftp_rename(app: AppHandle, id: String, from: String, to: String) -> Result<(), String> {
    blocking(move || app.state::<Files>().get(&id)?.client.rename(&from, &to)).await
}

#[tauri::command]
async fn sftp_delete(app: AppHandle, id: String, paths: Vec<String>) -> Result<(), String> {
    blocking(move || { let s = app.state::<Files>().get(&id)?; paths.iter().try_for_each(|p| s.client.delete(p)) }).await
}

#[derive(serde::Serialize, Clone)]
struct TransferEvent { transfer: String, name: String, done: u64, total: u64 }

/// Copies files and folders, to the server when `upload`. `transfer` is an id the window picked,
/// for the progress events and `sftp_cancel`. Returns the number of files and what was left out.
#[tauri::command]
async fn sftp_transfer(app: AppHandle, id: String, transfer: String, upload: bool, paths: Vec<String>, to: String) -> Result<(usize, Vec<String>), String> {
    blocking(move || {
        let files = app.state::<Files>();
        let s = files.get(&id)?;
        let stop = Arc::new(AtomicBool::new(false));
        files.transfers.lock().insert(transfer.clone(), stop.clone());
        let mut last: Option<Instant> = None;
        let mut tell = |name: &str, done: u64, total: u64| {
            if done < total && last.is_some_and(|l| l.elapsed() < Duration::from_millis(150)) { return; }
            last = Some(Instant::now());
            let _ = app.emit("sftp-progress", TransferEvent { transfer: transfer.clone(), name: name.into(), done, total });
        };
        let mut p = sftp::Progress::new(&stop, &mut tell);
        let res = if upload { s.client.upload(&paths.iter().map(PathBuf::from).collect::<Vec<_>>(), &to, &mut p) }
            else { s.client.download(&paths, std::path::Path::new(&to), &mut p) };
        files.transfers.lock().remove(&transfer);
        res
    }).await
}

#[tauri::command]
fn sftp_cancel(files: State<'_, Files>, transfer: String) {
    if let Some(s) = files.transfers.lock().get(&transfer) { s.store(true, Relaxed); }
}

// ---- port forwarding

fn tell_forwards(app: &AppHandle) { let _ = app.emit("forwards", app.state::<Forwards>().status()); }

#[tauri::command]
async fn forward_start(app: AppHandle, forward: store::Forward, host: store::Host, groups: Vec<store::Group>, logins: Vec<store::Login>) -> Result<(), String> {
    blocking(move || {
        let mut options = forward::options();
        options.extend(forward::args(&forward)?);
        let ready = prepare(app.state::<Vpns>().inner(), &host, &groups, &logins)?;
        let (cmd, ticket) = background_ssh(&app, &host.label, ready, options)?;
        let window = app.clone();
        app.state::<Forwards>().start(&forward.id, &forward.kind, cmd, Some(ticket), move || tell_forwards(&window))
    }).await
}

#[tauri::command]
async fn forward_stop(app: AppHandle, id: String) -> Result<(), String> {
    blocking(move || { app.state::<Forwards>().stop(&id); tell_forwards(&app); Ok(()) }).await
}

#[tauri::command]
fn forward_status(forwards: State<'_, Forwards>) -> Vec<forward::Status> { forwards.status() }

// ---- encrypted sync, see sync.rs

const SYNC_PASSWORD: &str = "sync-password";
const SYNC_PASSPHRASE: &str = "sync-passphrase";

/// What was fetched last, and then also what should be in the file.
#[derive(Default)]
struct Syncing(Mutex<Option<(sync::Fetched, Option<Store>)>>);

fn at_place<T>(app: &AppHandle, link: &store::SyncLink, password: Option<String>, passphrase: String, interactive: bool, f: impl FnOnce(&sync::Place) -> Result<T, String>) -> Result<T, String> {
    let window = app.clone();
    let asker = app.state::<Asker>();
    // a sync in the background must not interrupt with questions
    let ticket = asker.inner().as_ref().map(|a| a.register(move |q| if interactive { ask_window(&window, "Sync", q) } else { None }));
    let prepare = |c: &mut std::process::Command| ticket.as_ref().map_or(Ok(()), |t| t.apply(c));
    f(&sync::Place { link, password, passphrase, prepare: &prepare, repo: sync::repo_dir()? })
}

fn at_saved_place<T>(app: &AppHandle, interactive: bool, f: impl FnOnce(&sync::Place) -> Result<T, String>) -> Result<T, String> {
    let link = store::load()?.sync.ok_or("Sync is not set up")?;
    let passphrase = secrets::get(SYNC_PASSPHRASE).ok_or("The sync passphrase is not in the keyring: set the sync up again")?;
    at_place(app, &link, secrets::get(SYNC_PASSWORD), passphrase, interactive, f)
}

/// Checks the place and the passphrase, then remembers them. Returns the store and whether a sync file is there already.
#[tauri::command]
async fn sync_setup(app: AppHandle, kind: String, url: String, user: String, password: String, passphrase: String) -> Result<(Store, bool), String> {
    blocking(move || {
        if passphrase.chars().count() < 12 { return Err("Passphrase: at least 12 characters".into()); }
        let link = sync::link(&kind, &url, &user)?;
        let password = Some(password).filter(|p| !p.is_empty());
        let there = at_place(&app, &link, password.clone(), passphrase.clone(), true, |p| p.fetch())?;
        let keyring = |e| format!("Keyring: {e}");
        secrets::set(SYNC_PASSPHRASE, &passphrase).map_err(keyring)?;
        match password { Some(p) => secrets::set(SYNC_PASSWORD, &p), None => secrets::delete(SYNC_PASSWORD) }.map_err(keyring)?;
        sync::forget_base();
        let mut s = store::load()?;
        s.sync = Some(link);
        store::save(&s)?;
        Ok((s, there.exists()))
    }).await
}

/// Stops syncing on this computer; the hosts stay here and the file stays there.
#[tauri::command]
fn sync_off(syncing: State<'_, Syncing>) -> Result<Store, String> {
    *syncing.0.lock() = None;
    let mut s = store::load()?;
    s.sync = None;
    store::save(&s)?;
    sync::forget_base();
    let _ = secrets::delete(SYNC_PASSPHRASE);
    let _ = secrets::delete(SYNC_PASSWORD);
    Ok(s)
}

#[tauri::command]
async fn sync_fetch(app: AppHandle, interactive: bool) -> Result<(), String> {
    blocking(move || {
        let f = at_saved_place(&app, interactive, |p| p.fetch())?;
        *app.state::<Syncing>().0.lock() = Some((f, None));
        Ok(())
    }).await
}

/// Merges what was fetched into the window's store and saves it. Quick and on the main thread
/// like `save_store`, so the two never overlap.
#[tauri::command]
fn sync_merge(syncing: State<'_, Syncing>, store: Store) -> Result<sync::Merged, String> {
    let mut state = syncing.0.lock();
    let (fetched, content) = state.as_mut().ok_or("Nothing was fetched")?;
    let now = store.keep_shared(&store::load()?);
    if now.sync.is_none() { return Err("Sync is not set up".into()); }
    let (merged, file) = sync::merge_into(now, fetched, sync::load_base(), |id| secrets::get(id).is_some());
    store::save(&merged.store)?;
    *content = Some(file);
    Ok(merged)
}

/// Sends the merged entries, when `push`, and closes the round. None = another computer was
/// faster: fetch and merge again.
#[tauri::command]
async fn sync_push(app: AppHandle, interactive: bool, push: bool) -> Result<Option<u64>, String> {
    blocking(move || {
        let (fetched, content) = match app.state::<Syncing>().0.lock().take() { Some((f, Some(c))) => (f, c), _ => return Err("Nothing was merged".into()) };
        if push && at_saved_place(&app, interactive, |p| p.push(&content, &fetched))? == sync::Push::Behind { return Ok(None); }
        sync::save_base(&content)?;
        Ok(Some(SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)))
    }).await
}

#[tauri::command]
fn open_ssh(
    app: AppHandle,
    sessions: State<'_, Sessions>,
    vpns: State<'_, Vpns>,
    host: store::Host,
    groups: Vec<store::Group>,
    logins: Vec<store::Login>,
    cols: u16,
    rows: u16,
) -> Result<String, String> {
    let r = prepare(vpns.inner(), &host, &groups, &logins)?;
    sessions.spawn(app, "ssh", &r.args, cols, rows, r.secret, &r.env)
}

/// Store a login's password in the OS keyring. It is never read back by the UI.
#[tauri::command]
fn set_login_password(id: String, password: String) -> Result<(), String> {
    secrets::set(&id, &password)
}

#[tauri::command]
fn delete_login_password(id: String) -> Result<(), String> {
    secrets::delete(&id)
}

#[tauri::command]
fn open_local(app: AppHandle, sessions: State<'_, Sessions>, cols: u16, rows: u16) -> Result<String, String> {
    if cfg!(windows) { return sessions.spawn(app, "powershell.exe", &["-NoLogo".to_string()], cols, rows, None, &[]); }
    let shell = std::env::var("SHELL").unwrap_or_else(|_| "/bin/sh".into());
    sessions.spawn(app, &shell, &["-l".to_string()], cols, rows, None, &[])
}

#[tauri::command]
fn pty_write(sessions: State<'_, Sessions>, id: String, data: String) -> Result<(), String> {
    sessions.write(&id, data.as_bytes())
}

#[tauri::command]
fn pty_resize(sessions: State<'_, Sessions>, id: String, cols: u16, rows: u16) -> Result<(), String> {
    sessions.resize(&id, cols, rows)
}

#[tauri::command]
fn pty_kill(sessions: State<'_, Sessions>, id: String) -> Result<(), String> {
    sessions.kill(&id)
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let mut context = tauri::generate_context!();
    // Linux window managers can ignore the app's theme. Use the tab strip as the title bar.
    if cfg!(target_os = "linux") {
        if let Some(main) = context.config_mut().app.windows.iter_mut().find(|w| w.label == "main") {
            main.decorations = false;
        }
    }

    tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .plugin(tauri_plugin_process::init())
        .manage(Sessions::default())
        .manage(Asks::default())
        .manage(Files::default())
        .manage(Forwards::default())
        .manage(Syncing::default())
        .manage::<Asker>(askpass::Askpass::new().ok())
        .manage::<Vpns>(wg::Vpns::new(|id| secrets::get_long(&wg_secret(id))).ok())
        .invoke_handler(tauri::generate_handler![
            load_store,
            save_store,
            preview_import,
            server_connect,
            server_sync,
            server_add_host,
            server_update_host,
            server_delete_host,
            server_disconnect,
            export_ssh_config,
            answer_ask,
            sftp_open,
            sftp_close,
            sftp_list,
            sftp_mkdir,
            sftp_rename,
            sftp_delete,
            sftp_transfer,
            sftp_cancel,
            forward_start,
            forward_stop,
            forward_status,
            sync_setup,
            sync_off,
            sync_fetch,
            sync_merge,
            sync_push,
            apply_import,
            export_backup,
            import_backup,
            ssh_command,
            wg_import,
            wg_delete,
            wg_status,
            wg_disconnect,
            open_ssh,
            open_local,
            set_login_password,
            delete_login_password,
            pty_write,
            pty_resize,
            pty_kill
        ])
        .build(context)
        .expect("error while running ChickenWing")
        .run(|app, event| {
            // nothing of ours may go on in the background
            if let tauri::RunEvent::Exit = event {
                app.state::<Forwards>().stop_all();
                app.state::<Files>().sessions.lock().clear();
            }
        });
}
