// ChickenWing - a friendly SSH host manager on top of your system OpenSSH.
// SPDX-License-Identifier: GPL-3.0-or-later

mod pty;
mod secrets;
mod server;
mod store;

use pty::Sessions;
use store::Store;
use tauri::{AppHandle, State};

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
    if let (Some(login), Some(h)) = (host.login, done.store.hosts.iter_mut().find(|h| h.id == id)) {
        h.login = Some(login);
        store::save(&done.store)?;
    }
    Ok(done)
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
    s
}

#[tauri::command]
fn open_ssh(
    app: AppHandle,
    sessions: State<'_, Sessions>,
    host: store::Host,
    groups: Vec<store::Group>,
    logins: Vec<store::Login>,
    cols: u16,
    rows: u16,
) -> Result<String, String> {
    let (h, pw) = store::resolve_full(&host, &groups, &logins);
    let secret = pw.and_then(|id| secrets::get(&id));
    sessions.spawn(app, "ssh", &store::ssh_args(&h), cols, rows, secret)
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
    let shell = std::env::var("SHELL").unwrap_or_else(|_| "/bin/sh".into());
    sessions.spawn(app, &shell, &["-l".to_string()], cols, rows, None)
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
        .invoke_handler(tauri::generate_handler![
            load_store,
            save_store,
            preview_import,
            server_connect,
            server_sync,
            server_add_host,
            server_disconnect,
            apply_import,
            export_backup,
            import_backup,
            ssh_command,
            open_ssh,
            open_local,
            set_login_password,
            delete_login_password,
            pty_write,
            pty_resize,
            pty_kill
        ])
        .run(context)
        .expect("error while running ChickenWing");
}
