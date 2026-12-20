//! Paths, state files and log. Same files as the Python version: existing state keeps working.
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs;
use std::io::Write;
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};

pub fn home() -> PathBuf {
    PathBuf::from(std::env::var("HOME").unwrap_or_else(|_| "/".into()))
}
pub fn sup() -> PathBuf {
    home().join("Library/Application Support/KeePassXC Launcher")
}
pub fn file(name: &str) -> PathBuf {
    sup().join(name)
}
pub fn ensure_sup() {
    let d = sup();
    let _ = fs::create_dir_all(&d);
    let _ = fs::set_permissions(&d, fs::Permissions::from_mode(0o700));
}

pub fn now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

pub fn log(msg: &str) {
    let p = file("launcher.log");
    if fs::metadata(&p).map(|m| m.len() > 200_000).unwrap_or(false) {
        let _ = fs::rename(&p, file("launcher.log.1"));
    }
    if let Ok(mut f) = fs::OpenOptions::new().create(true).append(true).mode(0o600).open(&p) {
        let t = chrono::Local::now().format("%Y-%m-%d %H:%M:%S");
        let _ = writeln!(f, "{}  {}", t, msg);
    }
}

/// Atomic write with 0600 permissions.
pub fn write_private(path: &Path, data: &[u8]) -> std::io::Result<()> {
    let mut tmp = path.as_os_str().to_owned();
    tmp.push(".tmp");
    let tmp = PathBuf::from(tmp);
    {
        let mut f = fs::OpenOptions::new().write(true).create(true).truncate(true).mode(0o600).open(&tmp)?;
        f.write_all(data)?;
        f.sync_all()?;
    }
    fs::rename(&tmp, path)?;
    fs::set_permissions(path, fs::Permissions::from_mode(0o600))
}

pub fn read_lines(name: &str) -> Vec<String> {
    fs::read(file(name))
        .map(|b| String::from_utf8_lossy(&b).lines().filter(|l| !l.trim().is_empty()).map(String::from).collect())
        .unwrap_or_default()
}
pub fn write_lines(name: &str, ls: &[String]) {
    let mut s = String::new();
    for l in ls {
        s.push_str(l);
        s.push('\n');
    }
    let _ = write_private(&file(name), s.as_bytes());
}

pub type Dict<T> = BTreeMap<String, T>;
pub fn load_dict<T: for<'de> Deserialize<'de>>(name: &str) -> Dict<T> {
    fs::read(file(name)).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
}
pub fn save_dict<T: Serialize>(name: &str, d: &Dict<T>) {
    if let Ok(b) = serde_json::to_vec_pretty(d) {
        let _ = write_private(&file(name), &b);
    }
}

// state file names (kept as they were, in Italian, so existing user data keeps working)
pub const LIST: &str = "databases.txt";
pub const EXTRA: &str = "aggiunti.txt";
pub const LASTSEL: &str = "ultima_selezione.txt";
pub const NAMES: &str = "nomi.json";
pub const RECENT: &str = "recenti.json";
pub const EXCL_F: &str = "esclusi.json";
pub const EXCL_D: &str = "cartelle_escluse.json";
pub const TRASHLOG: &str = "cestino.json";
pub const VAULT: &str = "vault.kdbx";
pub const LEGACY_VAULT: &str = "vault.kpxv";

#[derive(Clone, Serialize, Deserialize, Debug, Default)]
pub struct TrashRec {
    pub tid: String,
    pub name: String,
    pub original: String,
    #[serde(default)]
    pub pretty: String,
    pub trashed: String,
    #[serde(default)]
    pub when: i64,
}
pub fn load_trash() -> Vec<TrashRec> {
    fs::read(file(TRASHLOG)).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
}
pub fn save_trash(v: &[TrashRec]) {
    if let Ok(b) = serde_json::to_vec_pretty(v) {
        let _ = write_private(&file(TRASHLOG), &b);
    }
}

/// Replaces `old` with `new` in a line file (no duplicates) and in JSON keys.
pub fn move_path_everywhere(old: &str, new: &str) {
    for f in [LIST, EXTRA, LASTSEL] {
        let ls = read_lines(f);
        if ls.iter().any(|l| l == old) {
            let mut seen = std::collections::HashSet::new();
            let out: Vec<String> =
                ls.into_iter().map(|l| if l == old { new.to_string() } else { l }).filter(|l| seen.insert(l.clone())).collect();
            write_lines(f, &out);
        }
    }
    for (f, is_str) in [(NAMES, true), (crate::clients::ASSIGN, true), (RECENT, false), (EXCL_F, false)] {
        if is_str {
            let mut d: Dict<String> = load_dict(f);
            if let Some(v) = d.remove(old) {
                d.insert(new.to_string(), v);
                save_dict(f, &d);
            }
        } else {
            let mut d: Dict<i64> = load_dict(f);
            if let Some(v) = d.remove(old) {
                d.insert(new.to_string(), v);
                save_dict(f, &d);
            }
        }
    }
}

pub fn new_token() -> String {
    use rand::RngCore;
    let mut b = [0u8; 6];
    rand::thread_rng().fill_bytes(&mut b);
    b.iter().map(|x| format!("{:02x}", x)).collect()
}
