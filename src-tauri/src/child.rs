// ChickenWing - starting other programs (ssh, git, a shell) with a clean environment, and
// finding this program again so that ssh can run it as a helper.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::ffi::{OsStr, OsString};
use std::path::PathBuf;
use std::process::Command;

/// What an AppImage adds to the environment for its own libraries has to go again before a
/// program of the system starts, or ssh loads the wrong OpenSSL. `None` = remove the variable.
pub fn clean_env() -> Vec<(OsString, Option<OsString>)> {
    match std::env::var_os("APPDIR").filter(|d| !d.is_empty() && std::env::var_os("APPIMAGE").is_some()) {
        Some(dir) => without_dir(&dir.to_string_lossy(), std::env::vars_os()),
        None => Vec::new(),
    }
}

fn without_dir(dir: &str, vars: impl Iterator<Item = (OsString, OsString)>) -> Vec<(OsString, Option<OsString>)> {
    let ours = |p: &str| p.strip_prefix(dir).is_some_and(|rest| rest.is_empty() || rest.starts_with('/'));
    vars.filter(|(k, _)| k != "APPDIR") // our own helpers still need it, see `helper_exe`
        .filter_map(|(k, v)| {
            let text = v.to_str()?;
            if !text.split(':').any(ours) { return None; }
            let kept: Vec<&str> = text.split(':').filter(|p| !p.is_empty() && !ours(p)).collect();
            Some((k, (!kept.is_empty()).then(|| kept.join(":").into())))
        })
        .collect()
}

/// A program of the system, started in the background: no console window on Windows.
pub fn background(program: impl AsRef<OsStr>) -> Command {
    #[cfg_attr(not(windows), allow(unused_mut))]
    let mut c = foreground(program);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        c.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    c
}

pub fn foreground(program: impl AsRef<OsStr>) -> Command {
    let mut c = Command::new(program);
    for (k, v) in clean_env() {
        match v { Some(v) => c.env(k, v), None => c.env_remove(k) };
    }
    c
}

/// This program, for ssh to run as a helper. Inside an AppImage the bare binary would not find
/// its libraries: AppRun of the same mount sets them up.
pub fn helper_exe() -> Result<PathBuf, String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    if let Some(dir) = std::env::var_os("APPDIR").map(PathBuf::from) {
        let run = dir.join("AppRun");
        if exe.starts_with(&dir) && run.exists() { return Ok(run); }
    }
    Ok(exe)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn appimage_paths_are_taken_out() {
        let vars = [
            ("PATH", "/tmp/.mount_x/usr/bin:/usr/bin:/bin"), ("LD_LIBRARY_PATH", "/tmp/.mount_x/usr/lib/:/tmp/.mount_x/lib"),
            ("HOME", "/home/a"), ("APPDIR", "/tmp/.mount_x"), ("OTHER", "/tmp/.mount_xyz/a"),
        ];
        let got = without_dir("/tmp/.mount_x", vars.iter().map(|(k, v)| (k.into(), v.into())));
        assert_eq!(got, vec![("PATH".into(), Some("/usr/bin:/bin".into())), ("LD_LIBRARY_PATH".into(), None)]);
    }
}
