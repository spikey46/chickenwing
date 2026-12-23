// ChickenWing - saved login passwords in the OS keyring (Secret Service on Linux).
// The password never goes to the web view: the UI can only set or delete it.
// SPDX-License-Identifier: GPL-3.0-or-later

const SERVICE: &str = "chickenwing";

fn entry(login_id: &str) -> Result<keyring::Entry, String> {
    keyring::Entry::new(SERVICE, login_id).map_err(|e| e.to_string())
}

pub fn set(login_id: &str, password: &str) -> Result<(), String> {
    entry(login_id)?.set_password(password).map_err(|e| e.to_string())
}

pub fn get(login_id: &str) -> Option<String> {
    entry(login_id).ok()?.get_password().ok()
}

pub fn delete(login_id: &str) -> Result<(), String> {
    match entry(login_id)?.delete_credential() {
        Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
        Err(e) => Err(e.to_string()),
    }
}
