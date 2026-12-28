// ChickenWing - files over SFTP: the system `ssh` opens the connection (`ssh -s host sftp`) and
// this speaks the protocol (version 3, what OpenSSH has) over its stdin and stdout.
// File names come from the other side: they are checked before they become local paths.
// SPDX-License-Identifier: GPL-3.0-or-later

use parking_lot::Mutex;
use serde::Serialize;
use std::collections::{HashMap, VecDeque};
use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::Relaxed};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::Arc;

const CHUNK: usize = 32 * 1024; // every server takes this much in one request
const WINDOW: usize = 64; // requests on their way at once, so a slow line is still used fully
const MAX_PACKET: usize = 4 * 1024 * 1024;

const OPEN: u8 = 3;
const CLOSE: u8 = 4;
const READ: u8 = 5;
const WRITE: u8 = 6;
const LSTAT: u8 = 7;
const OPENDIR: u8 = 11;
const READDIR: u8 = 12;
const REMOVE: u8 = 13;
const MKDIR: u8 = 14;
const RMDIR: u8 = 15;
const REALPATH: u8 = 16;
const STAT: u8 = 17;
const RENAME: u8 = 18;
const STATUS: u8 = 101;
const HANDLE: u8 = 102;
const DATA: u8 = 103;
const NAME: u8 = 104;
const ATTRS: u8 = 105;

const FAILURE: u32 = 4;

#[derive(Debug, Clone, PartialEq)]
enum Error { Eof, Remote(u32, String), Other(String) }

impl From<Error> for String {
    fn from(e: Error) -> String {
        match e {
            Error::Eof => "end of file".into(),
            Error::Remote(_, m) | Error::Other(m) => m,
        }
    }
}
type Res<T> = Result<T, Error>;
fn other(e: impl ToString) -> Error { Error::Other(e.to_string()) }

// ---------------------------------------------------------------------------------------------
// Packets

#[derive(Default)]
struct Body(Vec<u8>);
impl Body {
    fn u32(mut self, n: u32) -> Self { self.0.extend(n.to_be_bytes()); self }
    fn u64(mut self, n: u64) -> Self { self.0.extend(n.to_be_bytes()); self }
    fn bytes(mut self, b: &[u8]) -> Self { self.0.extend((b.len() as u32).to_be_bytes()); self.0.extend(b); self }
    fn str(self, s: &str) -> Self { self.bytes(s.as_bytes()) }
}

struct Reader<'a>(&'a [u8]);
impl<'a> Reader<'a> {
    fn take(&mut self, n: usize) -> Res<&'a [u8]> {
        if self.0.len() < n { return Err(other("The server sent a broken SFTP packet")); }
        let (a, b) = self.0.split_at(n);
        self.0 = b;
        Ok(a)
    }
    fn u32(&mut self) -> Res<u32> { Ok(u32::from_be_bytes(self.take(4)?.try_into().map_err(other)?)) }
    fn u64(&mut self) -> Res<u64> { Ok(u64::from_be_bytes(self.take(8)?.try_into().map_err(other)?)) }
    fn bytes(&mut self) -> Res<&'a [u8]> { let n = self.u32()? as usize; self.take(n) }
    fn str(&mut self) -> Res<String> { Ok(String::from_utf8_lossy(self.bytes()?).into_owned()) }
    fn attrs(&mut self) -> Res<Attrs> {
        let flags = self.u32()?;
        let mut a = Attrs::default();
        if flags & 1 != 0 { a.size = self.u64()?; }
        if flags & 2 != 0 { self.take(8)?; }
        if flags & 4 != 0 { a.mode = self.u32()?; }
        if flags & 8 != 0 { self.u32()?; a.mtime = self.u32()?; }
        if flags & 0x8000_0000 != 0 {
            for _ in 0..self.u32()? { self.bytes()?; self.bytes()?; }
        }
        Ok(a)
    }
}

#[derive(Default, Clone, Copy)]
struct Attrs { size: u64, mode: u32, mtime: u32 }
impl Attrs {
    fn is_dir(&self) -> bool { self.mode & 0o170000 == 0o040000 }
    fn is_link(&self) -> bool { self.mode & 0o170000 == 0o120000 }
    fn is_file(&self) -> bool { self.mode & 0o170000 == 0o100000 }
}

// ---------------------------------------------------------------------------------------------
// The connection: any thread may ask, one thread reads the answers and hands them out by id

type Answer = (u8, Vec<u8>);

pub struct Client {
    out: Mutex<Box<dyn Write + Send>>,
    /// None once the connection has ended.
    waiting: Arc<Mutex<Option<HashMap<u32, Sender<Answer>>>>>,
    next: AtomicU32,
}

fn read_packet(r: &mut impl Read) -> std::io::Result<Vec<u8>> {
    let mut len = [0u8; 4];
    r.read_exact(&mut len)?;
    let len = u32::from_be_bytes(len) as usize;
    if len == 0 || len > MAX_PACKET { return Err(std::io::Error::other("not an SFTP answer")); }
    let mut p = vec![0u8; len];
    r.read_exact(&mut p)?;
    Ok(p)
}

#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct Entry {
    pub name: String,
    /// "dir", "file", "link" or "other"
    pub kind: &'static str,
    /// Can be opened as a folder: a folder, or a link to one.
    pub dir: bool,
    pub size: u64,
    pub mtime: u32,
    pub mode: u32,
}

impl Client {
    pub fn start(mut input: impl Read + Send + 'static, mut out: impl Write + Send + 'static) -> Result<Client, String> {
        out.write_all(&[0, 0, 0, 5, 1, 0, 0, 0, 3]).and_then(|_| out.flush()).map_err(|e| e.to_string())?;
        // what a login script prints ends up here too, and reads as an absurd length
        let hello = read_packet(&mut input).map_err(|e| if e.kind() == std::io::ErrorKind::UnexpectedEof { "The connection closed".to_string() }
            else { "The server did not answer as an SFTP server (does a login script print something?)".into() })?;
        if hello[0] != 2 { return Err("The server did not answer as an SFTP server".into()); }
        let waiting = Arc::new(Mutex::new(Some(HashMap::<u32, Sender<Answer>>::new())));
        let map = waiting.clone();
        std::thread::Builder::new().name("sftp".into()).spawn(move || {
            while let Ok(p) = read_packet(&mut input) {
                if p.len() < 5 { break; }
                let id = u32::from_be_bytes([p[1], p[2], p[3], p[4]]);
                let to = map.lock().as_mut().and_then(|m| m.remove(&id));
                if let Some(to) = to { let _ = to.send((p[0], p[5..].to_vec())); }
            }
            *map.lock() = None; // whoever still waits is told
        }).map_err(|e| e.to_string())?;
        Ok(Client { out: Mutex::new(Box::new(out)), waiting, next: AtomicU32::new(1) })
    }

    #[cfg(all(test, unix))]
    fn alive(&self) -> bool { self.waiting.lock().is_some() }

    fn send(&self, kind: u8, body: Body) -> Res<Receiver<Answer>> {
        let id = self.next.fetch_add(1, Relaxed);
        let (tx, rx) = mpsc::channel();
        self.waiting.lock().as_mut().ok_or(other("The connection is closed"))?.insert(id, tx);
        let mut p = Vec::with_capacity(body.0.len() + 9);
        p.extend((body.0.len() as u32 + 5).to_be_bytes());
        p.push(kind);
        p.extend(id.to_be_bytes());
        p.extend(body.0);
        let mut out = self.out.lock();
        out.write_all(&p).and_then(|_| out.flush()).map_err(|_| other("The connection is closed"))?;
        Ok(rx)
    }

    /// The answer's body when it is of the wanted kind; a status becomes an error.
    fn answer(rx: Receiver<Answer>, want: u8) -> Res<Vec<u8>> {
        let (kind, body) = rx.recv().map_err(|_| other("The connection is closed"))?;
        if kind == STATUS {
            let mut r = Reader(&body);
            let code = r.u32()?;
            let text = r.str().unwrap_or_default();
            return match code {
                0 if want == STATUS => Ok(Vec::new()),
                1 => Err(Error::Eof),
                2 => Err(Error::Remote(2, "No such file or folder".into())),
                3 => Err(Error::Remote(3, "Permission denied".into())),
                c => Err(Error::Remote(c, if text.is_empty() || text == "Failure" { "The server refused (Failure)".into() } else { text })),
            };
        }
        if kind == want { Ok(body) } else { Err(other("The server sent an unexpected SFTP answer")) }
    }

    fn ask(&self, kind: u8, body: Body, want: u8) -> Res<Vec<u8>> { Self::answer(self.send(kind, body)?, want) }

    fn stat(&self, kind: u8, path: &str) -> Res<Attrs> { Reader(&self.ask(kind, Body::default().str(path), ATTRS)?).attrs() }

    fn handle(&self, kind: u8, body: Body) -> Res<Vec<u8>> { Ok(Reader(&self.ask(kind, body, HANDLE)?).bytes()?.to_vec()) }

    fn close(&self, h: &[u8]) -> Res<()> { self.ask(CLOSE, Body::default().bytes(h), STATUS).map(|_| ()) }

    /// The full path of `path`; "." is the home folder.
    pub fn real(&self, path: &str) -> Result<String, String> {
        let b = self.ask(REALPATH, Body::default().str(path), NAME)?;
        let mut r = Reader(&b);
        r.u32()?;
        Ok(r.str()?)
    }

    fn read_dir(&self, path: &str) -> Res<Vec<(String, Attrs)>> {
        let h = self.handle(OPENDIR, Body::default().str(path))?;
        let mut out = Vec::new();
        let res = loop {
            match self.ask(READDIR, Body::default().bytes(&h), NAME) {
                Ok(b) => {
                    let mut r = Reader(&b);
                    for _ in 0..r.u32()? {
                        let name = r.str()?;
                        r.bytes()?; // the `ls -l` line
                        let a = r.attrs()?;
                        if name != "." && name != ".." { out.push((name, a)); }
                    }
                }
                Err(Error::Eof) => break Ok(out),
                Err(e) => break Err(e),
            }
        };
        let _ = self.close(&h);
        res
    }

    pub fn list(&self, path: &str) -> Result<Vec<Entry>, String> {
        let found = self.read_dir(path)?;
        // where the links lead: all asked at once
        let links: HashMap<usize, Receiver<Answer>> = found.iter().enumerate().filter(|(_, (_, a))| a.is_link())
            .map(|(i, (n, _))| Ok((i, self.send(STAT, Body::default().str(&join(path, n)))?))).collect::<Res<_>>()?;
        let mut dirs: std::collections::HashSet<usize> = Default::default();
        for (i, rx) in links {
            if Self::answer(rx, ATTRS).and_then(|b| Reader(&b).attrs()).is_ok_and(|a| a.is_dir()) { dirs.insert(i); }
        }
        Ok(found.into_iter().enumerate().map(|(i, (name, a))| Entry {
            name,
            kind: if a.is_dir() { "dir" } else if a.is_link() { "link" } else if a.is_file() { "file" } else { "other" },
            dir: a.is_dir() || dirs.contains(&i),
            size: a.size, mtime: a.mtime, mode: a.mode & 0o7777,
        }).collect())
    }

    pub fn mkdir(&self, path: &str) -> Result<(), String> {
        match self.ask(MKDIR, Body::default().str(path).u32(0), STATUS) {
            Err(Error::Remote(FAILURE, _)) if self.stat(LSTAT, path).is_ok() => Err("There is already something with this name".into()),
            r => Ok(r.map(|_| ())?),
        }
    }

    pub fn rename(&self, from: &str, to: &str) -> Result<(), String> {
        // some servers would replace the other file
        if self.stat(LSTAT, to).is_ok() { return Err("There is already something with this name".into()); }
        Ok(self.ask(RENAME, Body::default().str(from).str(to), STATUS).map(|_| ())?)
    }

    /// Deletes a file, a link (never what it leads to) or a folder with everything in it.
    pub fn delete(&self, path: &str) -> Result<(), String> {
        if path.trim_end_matches('/').is_empty() { return Err("Not the whole disk".into()); }
        self.delete_at(path).map_err(|e| format!("{path}: {}", String::from(e)))
    }

    fn delete_at(&self, path: &str) -> Res<()> {
        if !self.stat(LSTAT, path)?.is_dir() { return self.ask(REMOVE, Body::default().str(path), STATUS).map(|_| ()); }
        for (name, _) in self.read_dir(path)? { self.delete_at(&join(path, &name))?; }
        self.ask(RMDIR, Body::default().str(path), STATUS).map(|_| ())
    }
}

pub fn join(dir: &str, name: &str) -> String {
    if dir.ends_with('/') { format!("{dir}{name}") } else { format!("{dir}/{name}") }
}

/// A name from the server as a name on this computer: one plain path component, nothing else.
fn local_name(name: &str) -> Result<&str, String> {
    let bad = name.is_empty() || name == "." || name == ".." || name.contains(['/', '\0'])
        || (cfg!(windows) && (name.contains(['\\', ':', '*', '?', '"', '<', '>', '|']) || name.chars().any(char::is_control) || name.ends_with(['.', ' '])));
    if bad { Err(format!("{name:?} cannot be a file name on this computer")) } else { Ok(name) }
}

/// `name` in `dir`, or "name (2)" and so on when it is taken: a download never replaces a file.
fn free_path(dir: &Path, name: &str) -> PathBuf {
    let p = dir.join(name);
    if fs::symlink_metadata(&p).is_err() { return p; }
    let (stem, ext) = match name.rfind('.').filter(|i| *i > 0) { Some(i) => name.split_at(i), None => (name, "") };
    (2..).map(|n| dir.join(format!("{stem} ({n}){ext}"))).find(|p| fs::symlink_metadata(p).is_err()).unwrap_or(p)
}

// ---------------------------------------------------------------------------------------------
// Transfers

/// How far a transfer is; `tell` is called often, the caller thins it out.
pub struct Progress<'a> {
    pub stop: &'a AtomicBool,
    pub tell: &'a mut dyn FnMut(&str, u64, u64),
    done: u64,
    total: u64,
}

impl<'a> Progress<'a> {
    pub fn new(stop: &'a AtomicBool, tell: &'a mut dyn FnMut(&str, u64, u64)) -> Self { Progress { stop, tell, done: 0, total: 0 } }
    fn step(&mut self, name: &str, n: usize) -> Result<(), String> {
        self.done += n as u64;
        (self.tell)(name, self.done, self.total);
        if self.stop.load(Relaxed) { Err("Cancelled".into()) } else { Ok(()) }
    }
}

struct Job { from: String, to: PathBuf, size: u64, #[cfg_attr(not(unix), allow(dead_code))] mode: u32 }

impl Client {
    /// Downloads files and folders into `dir`. Returns how many files, and the ones left out
    /// (links to folders, devices, names this computer cannot have).
    pub fn download(&self, paths: &[String], dir: &Path, p: &mut Progress) -> Result<(usize, Vec<String>), String> {
        let (mut jobs, mut skipped) = (Vec::new(), Vec::new());
        for path in paths {
            let name = path.trim_end_matches('/').rsplit('/').next().unwrap_or("");
            let a = self.stat(STAT, path)?;
            match local_name(name) {
                Ok(n) => self.plan(path, a, free_path(dir, n), &mut jobs, &mut skipped, p)?,
                Err(_) => skipped.push(path.clone()),
            }
        }
        p.total = jobs.iter().map(|j| j.size).sum();
        for j in &jobs { self.download_file(j, p).map_err(|e| if e == "Cancelled" { e } else { format!("{}: {e}", j.from) })?; }
        Ok((jobs.len(), skipped))
    }

    fn plan(&self, from: &str, a: Attrs, to: PathBuf, jobs: &mut Vec<Job>, skipped: &mut Vec<String>, p: &mut Progress) -> Result<(), String> {
        p.step(from, 0)?;
        if a.is_dir() {
            fs::create_dir_all(&to).map_err(|e| format!("{}: {e}", to.display()))?;
            for (name, a) in self.read_dir(from)? {
                let path = join(from, &name);
                // a link to a file is fetched as the file; a link to a folder could lead in circles
                let a = if a.is_link() { self.stat(STAT, &path).ok().filter(|a| !a.is_dir()) } else { Some(a) };
                match (a, local_name(&name)) {
                    // two names that differ only in case are one file on Windows and macOS
                    (Some(a), Ok(n)) => { let to = if a.is_dir() { to.join(n) } else { free_path(&to, n) }; self.plan(&path, a, to, jobs, skipped, p)? }
                    _ => skipped.push(path),
                }
            }
        } else if a.is_file() || a.mode == 0 {
            jobs.push(Job { from: from.into(), to, size: a.size, mode: a.mode });
        } else {
            skipped.push(from.into());
        }
        Ok(())
    }

    fn download_file(&self, j: &Job, p: &mut Progress) -> Result<(), String> {
        let h = self.handle(OPEN, Body::default().str(&j.from).u32(1).u32(0))?;
        // written next to its place and renamed when whole
        let part = PathBuf::from(format!("{}.{}.part", j.to.display(), &crate::store::new_id()[..8]));
        let res = (|| {
            let mut o = fs::OpenOptions::new();
            o.write(true).create_new(true);
            #[cfg(unix)]
            std::os::unix::fs::OpenOptionsExt::mode(&mut o, if j.mode == 0 { 0o644 } else { j.mode & 0o777 | 0o600 });
            let mut f = o.open(&part).map_err(|e| format!("{}: {e}", part.display()))?;
            self.read_all(&h, &mut f, &j.from, p)?;
            f.flush().map_err(|e| e.to_string())?;
            drop(f);
            fs::rename(&part, free_path(j.to.parent().unwrap_or(Path::new(".")), &j.to.file_name().unwrap_or_default().to_string_lossy())).map_err(|e| e.to_string())
        })();
        let _ = self.close(&h);
        if res.is_err() { let _ = fs::remove_file(&part); }
        res
    }

    fn read_all(&self, h: &[u8], f: &mut fs::File, name: &str, p: &mut Progress) -> Result<(), String> {
        let ask = |at: u64, n: usize| self.send(READ, Body::default().bytes(h).u64(at).u32(n as u32));
        let mut sent = VecDeque::new();
        let mut at = 0u64;
        loop {
            // asks past the end too: a size of 0 may be a file in /proc
            while sent.len() < WINDOW { sent.push_back((at, ask(at, CHUNK)?)); at += CHUNK as u64; }
            let Some((start, rx)) = sent.pop_front() else { return Ok(()) };
            let (mut got, mut rx) = (0usize, rx);
            loop {
                let b = match Self::answer(rx, DATA) { Ok(b) => b, Err(Error::Eof) => return Ok(()), Err(e) => return Err(e.into()) };
                let d = Reader(&b).bytes()?;
                if d.is_empty() { return Ok(()); }
                f.write_all(d).map_err(|e| e.to_string())?;
                got += d.len();
                p.step(name, d.len())?;
                if got >= CHUNK { break; }
                rx = ask(start + got as u64, CHUNK - got)?; // a short answer: the rest of this piece
            }
        }
    }

    /// Uploads files and folders into the remote folder `dir`; files already there are replaced.
    pub fn upload(&self, paths: &[PathBuf], dir: &str, p: &mut Progress) -> Result<(usize, Vec<String>), String> {
        let (mut files, mut dirs, mut skipped) = (Vec::new(), Vec::new(), Vec::new());
        for path in paths {
            let name = path.file_name().ok_or("Not a file")?.to_string_lossy();
            gather(path, join(dir, &name), &mut files, &mut dirs, &mut skipped)?;
        }
        p.total = files.iter().map(|(_, _, n)| n).sum();
        for d in dirs {
            if let Err(e) = self.ask(MKDIR, Body::default().str(&d).u32(0), STATUS) {
                if !self.stat(STAT, &d).is_ok_and(|a| a.is_dir()) { return Err(format!("{d}: {}", String::from(e))); }
            }
        }
        for (from, to, _) in &files { self.upload_file(from, to, p).map_err(|e| if e == "Cancelled" { e } else { format!("{to}: {e}") })?; }
        Ok((files.len(), skipped))
    }

    fn upload_file(&self, from: &Path, to: &str, p: &mut Progress) -> Result<(), String> {
        let mut f = fs::File::open(from).map_err(|e| e.to_string())?;
        #[cfg(unix)]
        let mode = std::os::unix::fs::PermissionsExt::mode(&f.metadata().map_err(|e| e.to_string())?.permissions()) & 0o777;
        #[cfg(not(unix))]
        let mode = 0o644;
        let open = |flags: u32| self.handle(OPEN, Body::default().str(to).u32(flags).u32(4).u32(mode));
        // a new file (write, create, exclusive) may be removed again when the upload breaks off
        let (h, new) = match open(2 | 8 | 0x20) { Ok(h) => (h, true), Err(_) => (open(2 | 8 | 0x10)?, false) };
        let res = (|| {
            let mut sent = VecDeque::new();
            let mut at = 0u64;
            let mut buf = vec![0u8; CHUNK];
            loop {
                let n = f.read(&mut buf).map_err(|e| e.to_string())?;
                if n > 0 { sent.push_back((n, self.send(WRITE, Body::default().bytes(&h).u64(at).bytes(&buf[..n]))?)); at += n as u64; }
                if n == 0 || sent.len() >= WINDOW {
                    let Some((n, rx)) = sent.pop_front() else { return Ok(()) };
                    Self::answer(rx, STATUS)?;
                    p.step(to, n)?;
                }
            }
        })();
        let closed = self.close(&h).map_err(String::from);
        if res.is_err() && new { let _ = self.ask(REMOVE, Body::default().str(to), STATUS); }
        res.and(closed)
    }
}

fn gather(from: &Path, to: String, files: &mut Vec<(PathBuf, String, u64)>, dirs: &mut Vec<String>, skipped: &mut Vec<String>) -> Result<(), String> {
    let err = |e: std::io::Error| format!("{}: {e}", from.display());
    let link = fs::symlink_metadata(from).map_err(err)?.is_symlink();
    let Ok(m) = fs::metadata(from) else { skipped.push(from.display().to_string()); return Ok(()) };
    if m.is_file() {
        files.push((from.into(), to, m.len()));
    } else if m.is_dir() && !link {
        dirs.push(to.clone());
        for e in fs::read_dir(from).map_err(err)? {
            let e = e.map_err(err)?;
            gather(&e.path(), join(&to, &e.file_name().to_string_lossy()), files, dirs, skipped)?;
        }
    } else {
        skipped.push(from.display().to_string());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_from_the_server_stay_in_the_folder() {
        for bad in ["", ".", "..", "../x", "a/b", "/etc/passwd", "a\0b"] { assert!(local_name(bad).is_err(), "{bad:?}"); }
        assert!(local_name("report (1).pdf").is_ok() && local_name("..hidden").is_ok());
        if cfg!(windows) { for bad in ["..\\x", "C:x", "a:stream", "x."] { assert!(local_name(bad).is_err(), "{bad:?}"); } }
    }

    /// Against the real sftp-server of OpenSSH, over a pipe. Where there is none, nothing to test.
    #[cfg(unix)]
    fn server() -> Option<(Client, std::process::Child)> {
        let exe = ["/usr/lib/openssh/sftp-server", "/usr/libexec/sftp-server", "/usr/libexec/openssh/sftp-server"].into_iter().find(|p| Path::new(p).exists())?;
        let mut c = std::process::Command::new(exe).stdin(std::process::Stdio::piped()).stdout(std::process::Stdio::piped()).spawn().unwrap();
        Some((Client::start(c.stdout.take().unwrap(), c.stdin.take().unwrap()).unwrap(), c))
    }

    #[cfg(unix)]
    #[test]
    fn files_go_there_and_back() {
        let Some((c, mut child)) = server() else { return };
        let dir = std::env::temp_dir().join(format!("cw-sftp-{}", crate::store::new_id()));
        let (local, remote, back) = (dir.join("local/tree"), dir.join("remote"), dir.join("back"));
        for d in [&local.join("sub/empty"), &remote, &back] { fs::create_dir_all(d).unwrap(); }
        let big: Vec<u8> = (0..5_000_003u32).map(|i| (i.wrapping_mul(2654435761) >> 13) as u8).collect();
        fs::write(local.join("big.bin"), &big).unwrap();
        fs::write(local.join("sub/žaba.txt"), "kva").unwrap();
        fs::write(local.join("zero"), "").unwrap();
        std::os::unix::fs::symlink(&dir, local.join("loop")).unwrap();
        let r = remote.to_str().unwrap();

        let stop = AtomicBool::new(false);
        let mut last = (0, 0);
        let mut tell = |_: &str, d, t| last = (d, t);
        let (n, skipped) = c.upload(&[local.clone()], r, &mut Progress::new(&stop, &mut tell)).unwrap();
        assert_eq!((n, skipped.len(), last), (3, 1, (5_000_006, 5_000_006)));
        c.upload(&[local.join("big.bin")], &format!("{r}/tree"), &mut Progress::new(&stop, &mut |_, _, _| {})).unwrap(); // replaced
        assert!(fs::read(remote.join("tree/big.bin")).unwrap() == big);

        std::os::unix::fs::symlink("tree", remote.join("to-dir")).unwrap();
        std::os::unix::fs::symlink("missing", remote.join("broken")).unwrap();
        let mut l = c.list(r).unwrap();
        l.sort_by(|a, b| a.name.cmp(&b.name));
        assert_eq!(l.iter().map(|e| (e.name.as_str(), e.kind, e.dir)).collect::<Vec<_>>(), [("broken", "link", false), ("to-dir", "link", true), ("tree", "dir", true)]);
        assert_eq!(c.real(&format!("{r}/tree/../tree")).unwrap(), fs::canonicalize(remote.join("tree")).unwrap().to_str().unwrap());

        let get = |stop: &AtomicBool| c.download(&[format!("{r}/tree")], &back, &mut Progress::new(stop, &mut |_, _, _| {}));
        assert_eq!(get(&stop).unwrap(), (3, vec![]));
        assert!(fs::read(back.join("tree/big.bin")).unwrap() == big);
        assert_eq!(fs::read_to_string(back.join("tree/sub/žaba.txt")).unwrap(), "kva");
        assert!(back.join("tree/sub/empty").is_dir());
        get(&stop).unwrap();
        assert!(back.join("tree (2)/zero").exists()); // the first one is not touched
        // a size of 0 that is not true
        if Path::new("/proc/version").exists() {
            c.download(&["/proc/version".into()], &back, &mut Progress::new(&stop, &mut |_, _, _| {})).unwrap();
            assert_eq!(fs::read(back.join("version")).unwrap(), fs::read("/proc/version").unwrap());
        }

        // cancelled half way: nothing half is left, on either side
        let stop2 = AtomicBool::new(false);
        let mut halfway = |_: &str, d: u64, _: u64| if d > 1_000_000 { stop2.store(true, Relaxed) };
        fs::create_dir_all(dir.join("c")).unwrap();
        assert_eq!(c.download(&[format!("{r}/tree/big.bin")], &dir.join("c"), &mut Progress::new(&stop2, &mut halfway)).unwrap_err(), "Cancelled");
        assert_eq!(fs::read_dir(dir.join("c")).unwrap().count(), 0);
        stop2.store(false, Relaxed);
        assert_eq!(c.upload(&[local.join("big.bin")], r, &mut Progress::new(&stop2, &mut halfway)).unwrap_err(), "Cancelled");
        assert!(!remote.join("big.bin").exists());

        c.mkdir(&format!("{r}/new")).unwrap();
        assert!(c.mkdir(&format!("{r}/new")).unwrap_err().contains("already"));
        assert!(c.rename(&format!("{r}/new"), &format!("{r}/tree")).unwrap_err().contains("already"));
        c.rename(&format!("{r}/new"), &format!("{r}/newer")).unwrap();
        c.delete(&format!("{r}/to-dir")).unwrap(); // the link, not the folder behind it
        assert!(remote.join("tree/zero").exists());
        c.delete(&format!("{r}/tree")).unwrap();
        assert!(!remote.join("tree").exists() && c.delete("/").is_err());
        assert_eq!(c.list(&format!("{r}/tree")).unwrap_err(), "No such file or folder");

        child.kill().unwrap();
        child.wait().unwrap();
        assert_eq!(c.list(r).unwrap_err(), "The connection is closed");
        assert!(!c.alive());
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn noise_before_the_protocol_is_explained() {
        let e = Client::start(&b"Welcome to web-01!\n"[..], std::io::sink()).err().unwrap();
        assert!(e.contains("login script"), "{e}");
        assert_eq!(Client::start(&b""[..], std::io::sink()).err().unwrap(), "The connection closed");
    }
}
