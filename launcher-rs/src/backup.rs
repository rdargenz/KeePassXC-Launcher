//! Backups of the vault in a folder chosen by the user: one subfolder per backup
//! ("YYYY-MM-DD_hh-mm-ss") with backup.zip (vault.kdbx and app state), database.zip (a copy of every known .kdbx) and manifest.json, plus a retention policy.
//! Older backups have loose files: restore still reads them.
//! Cleanup only touches the subfolders created here (name in this format and a manifest present).
use crate::i18n::tr;
use crate::config::{self, now};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicI64, Ordering};

pub const SETTINGS: &str = "backup.json";
pub const ZIP: &str = "backup.zip";
/// Second file of every backup: copies of all the known `.kdbx` files (the first holds the vault and the app state).
pub const DB_ZIP: &str = "database.zip";
/// Folder inside the zip with the copies of the known `.kdbx` files. Restoring the vault does not touch it: the original files stay where they are.
const DB_DIR: &str = "database";

/// Files copied in every backup (those that do not exist are skipped).
const FILES: [&str; 7] =
    [config::VAULT, crate::clients::NODES, crate::clients::ASSIGN, config::NAMES, config::EXCL_F, config::EXCL_D, config::EXTRA];

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Settings {
    pub dir: Option<String>,
    /// how many backups to keep at most
    pub keep: usize,
    /// delete backups older than N days (0 = never); the most recent one is always kept
    pub days: u32,
    /// automatic backup after every change to the vault
    pub auto: bool,
}
impl Default for Settings {
    fn default() -> Self {
        Settings { dir: None, keep: 30, days: 90, auto: true }
    }
}
pub fn settings() -> Settings {
    std::fs::read(config::file(SETTINGS)).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
}
pub fn save_settings(s: &Settings) {
    if let Ok(b) = serde_json::to_vec_pretty(s) {
        let _ = config::write_private(&config::file(SETTINGS), &b);
    }
}

#[derive(Serialize, Deserialize)]
struct Manifest {
    app: String,
    version: String,
    created: i64,
    reason: String,
    files: Vec<String>,
    /// copies of the known `.kdbx` files, inside the zip under `database/` (original path → name in the zip)
    #[serde(default)]
    databases: Vec<(String, String)>,
}

#[derive(Clone, Debug)]
pub struct Info {
    pub name: String,
    pub path: PathBuf,
    pub created: i64,
    pub reason: String,
    pub has_vault: bool,
    /// how many known databases it contains (0 for backups without copies)
    pub n_dbs: usize,
    /// result of the last restore test
    pub check: Option<Check>,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Check {
    pub when: i64,
    pub ok: bool,
    pub detail: String,
}
const CHECK: &str = "verify.json";

// ---------- automatic backup with a wait (debounce) ----------
static LAST_CHANGE: AtomicI64 = AtomicI64::new(0);
static LAST_BACKUP: AtomicI64 = AtomicI64::new(0);
static LAST_FAIL: AtomicI64 = AtomicI64::new(0);
/// After an error (unreachable folder…) the automatic backup only retries after this pause.
const RETRY_AFTER: i64 = 300;
/// Deletes the backup's temporary folder however the function exits (after the `rename` it no longer exists).
struct TmpGuard(PathBuf);
impl Drop for TmpGuard {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}
/// One backup/restore at a time: two runs in the same second would use the same folder.
static RUN: std::sync::Mutex<()> = std::sync::Mutex::new(());
/// To be called after every change to the vault.
pub fn touch() {
    LAST_CHANGE.store(now(), Ordering::SeqCst);
}
/// Is there a change not yet saved in a backup, idle for at least `quiet` seconds?
pub fn due(quiet: i64) -> bool {
    let c = LAST_CHANGE.load(Ordering::SeqCst);
    let fail = LAST_FAIL.load(Ordering::SeqCst);
    if fail > LAST_BACKUP.load(Ordering::SeqCst) && now() - fail < RETRY_AFTER {
        return false;
    }
    c > LAST_BACKUP.load(Ordering::SeqCst) && now() - c >= quiet
}

fn is_backup_name(n: &str) -> bool {
    // YYYY-MM-DD_hh-mm-ss, possibly with a "-2", "-3"… suffix
    let b = n.as_bytes();
    b.len() >= 19
        && b[..19].iter().enumerate().all(|(i, c)| match i {
            4 | 7 | 13 | 16 => *c == b'-',
            10 => *c == b'_',
            _ => c.is_ascii_digit(),
        })
}

pub fn list(dir: &str) -> Vec<Info> {
    let mut v: Vec<Info> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| {
            let name = e.file_name().to_string_lossy().into_owned();
            let path = e.path();
            if !is_backup_name(&name) || !path.is_dir() {
                return None;
            }
            let m: Manifest = serde_json::from_slice(&std::fs::read(path.join("manifest.json")).ok()?).ok()?;
            let has_vault = m.files.iter().any(|f| f == config::VAULT) && (path.join(ZIP).is_file() || path.join(config::VAULT).is_file());
            let check = std::fs::read(path.join(CHECK)).ok().and_then(|b| serde_json::from_slice(&b).ok());
            Some(Info { has_vault, n_dbs: m.databases.len(), name, path, created: m.created, reason: m.reason, check })
        })
        .collect();
    v.sort_by(|a, b| b.created.cmp(&a.created).then(b.name.cmp(&a.name)));
    v
}

/// Creates a backup. Ok(None) if the folder is not set.
pub fn run(reason: &str) -> Result<Option<PathBuf>, String> {
    let _g = RUN.lock().unwrap_or_else(|e| e.into_inner());
    let r = run_locked(reason, true);
    if r.is_err() {
        LAST_FAIL.store(now(), Ordering::SeqCst);
    }
    r
}

/// `retention`: false for the backup made before a restore, so retention does not delete
/// the very backup being restored.
fn run_locked(reason: &str, retention: bool) -> Result<Option<PathBuf>, String> {
    let s = settings();
    let Some(dir) = s.dir.clone().filter(|d| !d.is_empty()) else { return Ok(None) };
    let root = Path::new(&dir);
    if !root.is_dir() {
        return Err(tf!("The backup folder does not exist: {}", dir));
    }
    let stamp = chrono::Local::now().format("%Y-%m-%d_%H-%M-%S").to_string();
    let mut target = root.join(&stamp);
    let mut k = 2;
    while target.exists() {
        target = root.join(format!("{stamp}-{k}"));
        k += 1;
    }
    let tmp = root.join(format!(".{}.tmp", target.file_name().unwrap().to_string_lossy()));
    let _ = std::fs::remove_dir_all(&tmp);
    std::fs::create_dir_all(&tmp).map_err(|e| tf!("Cannot create the backup: {}", e))?;
    let _guard = TmpGuard(tmp.clone());
    let staging = tmp.join("files");
    std::fs::create_dir_all(&staging).map_err(|e| e.to_string())?;
    let mut copied = Vec::new();
    for f in FILES {
        let src = config::file(f);
        if src.is_file() {
            let data = std::fs::read(&src).map_err(|e| format!("{f}: {e}"))?;
            config::write_private(&staging.join(f), &data).map_err(|e| format!("{f}: {e}"))?;
            copied.push(f.to_string());
        }
    }
    // copy of all the known .kdbx files: identical files are copied once; unreadable ones
    // or not yet downloaded from the cloud (no blocks on disk) are skipped, so as not to force a download
    let mut dbs: Vec<(String, String)> = Vec::new();
    let mut skipped = 0;
    let mut by_hash: std::collections::HashMap<String, String> = std::collections::HashMap::new();
    let dstaging = tmp.join("files-db");
    let ddir = dstaging.join(DB_DIR);
    for p in crate::scan::censiti() {
        use std::os::unix::fs::MetadataExt;
        match std::fs::metadata(&p) {
            Ok(m) if m.len() == 0 || m.blocks() > 0 => {}
            _ => {
                skipped += 1;
                continue;
            }
        }
        let Some(h) = crate::scan::sha256_file(&p) else {
            skipped += 1;
            continue;
        };
        if let Some(entry) = by_hash.get(&h) {
            dbs.push((p, entry.clone()));
            continue;
        }
        let entry = format!("{:03}_{}", by_hash.len() + 1, crate::scan::basename(&p));
        let r = std::fs::create_dir_all(&ddir).and_then(|_| std::fs::read(&p)).and_then(|d| config::write_private(&ddir.join(&entry), &d));
        match r {
            Ok(()) => {
                let e = format!("{DB_DIR}/{entry}");
                by_hash.insert(h, e.clone());
                dbs.push((p, e));
            }
            Err(_) => skipped += 1,
        }
    }
    // two separate zips (ditto is the macOS tool): vault and app state / database copies
    use std::os::unix::fs::PermissionsExt;
    let zip_dir = |src: &Path, name: &str| -> Result<(), String> {
        let zip = tmp.join(name);
        let ok = std::process::Command::new("ditto").args(["-c", "-k"]).arg(src).arg(&zip).status().map(|s| s.success()).unwrap_or(false);
        let _ = std::fs::remove_dir_all(src);
        if !ok || !zip.is_file() {
            return Err(tf!("Cannot create {}.", name));
        }
        let _ = std::fs::set_permissions(&zip, std::fs::Permissions::from_mode(0o600));
        Ok(())
    };
    zip_dir(&staging, ZIP)?;
    if !dbs.is_empty() {
        zip_dir(&dstaging, DB_ZIP)?;
    }
    let m = Manifest { app: "KeePassXC Launcher".into(), version: crate::update::VERSION.into(), created: now(), reason: reason.into(), files: copied, databases: dbs.clone() };
    config::write_private(&tmp.join("manifest.json"), &serde_json::to_vec_pretty(&m).unwrap()).map_err(|e| e.to_string())?;
    // the backup only appears when it is complete
    std::fs::rename(&tmp, &target).map_err(|e| tf!("Cannot complete the backup: {}", e))?;
    LAST_BACKUP.store(now(), Ordering::SeqCst);
    let removed = if retention { prune(&dir, &s) } else { 0 };
    config::log(&format!("backup {} ({reason}); retention: {removed} removed; {} databases copied ({} files), {skipped} skipped", target.display(), dbs.len(), by_hash.len()));
    Ok(Some(target))
}

/// Applies the retention policy. Returns how many backups it deleted.
pub fn prune(dir: &str, s: &Settings) -> usize {
    let all = list(dir);
    let limit = now() - s.days as i64 * 86_400;
    let mut n = 0;
    for (i, b) in all.iter().enumerate() {
        if i == 0 {
            continue; // the most recent one is always kept
        }
        let too_many = i >= s.keep.max(1);
        let too_old = s.days > 0 && b.created < limit;
        if (too_many || too_old) && std::fs::remove_dir_all(&b.path).is_ok() {
            n += 1;
        }
    }
    n
}

/// Restores a backup: first saves the current state in a new backup, then copies the files back.
/// The caller must lock the vault and hold `vault::write_guard()`, then reload everything.
pub fn restore(b: &Path) -> Result<usize, String> {
    let _g = RUN.lock().unwrap_or_else(|e| e.into_inner());
    let m: Manifest = serde_json::from_slice(&std::fs::read(b.join("manifest.json")).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
    // extracts the zip into a temporary folder (old backups have loose files)
    let src = if b.join(ZIP).is_file() {
        let x = config::file("restore.tmp");
        let _ = std::fs::remove_dir_all(&x);
        std::fs::create_dir_all(&x).map_err(|e| e.to_string())?;
        let ok = std::process::Command::new("ditto").args(["-x", "-k"]).arg(b.join(ZIP)).arg(&x).status().map(|s| s.success()).unwrap_or(false);
        if !ok {
            let _ = std::fs::remove_dir_all(&x);
            return Err(tr("Cannot extract the backup zip.").into());
        }
        Some(x)
    } else {
        None
    };
    let dir = src.clone().unwrap_or_else(|| b.to_path_buf());
    let res = (|| -> Result<usize, String> {
        // all files must be present before touching the current state
        let mut data = Vec::new();
        for f in &m.files {
            if !FILES.contains(&f.as_str()) {
                continue; // known files only, never arbitrary paths from the manifest
            }
            data.push((f.clone(), std::fs::read(dir.join(f)).map_err(|e| format!("{f}: {e}"))?));
        }
        if let Err(e) = run_locked("before restore", false) {
            LAST_FAIL.store(now(), Ordering::SeqCst);
            return Err(e);
        }
        for (f, d) in &data {
            config::write_private(&config::file(f), d).map_err(|e| format!("{f}: {e}"))?;
        }
        Ok(data.len())
    })();
    if let Some(x) = src {
        let _ = std::fs::remove_dir_all(x);
    }
    let n = res?;
    config::log(&format!("restored backup {}", b.display()));
    Ok(n)
}

/// Where to put the restored databases.
pub enum DbDest {
    /// at the original paths; every file replaced is first saved as `<name>.before-restore-<date>.old.kdbx`
    Originals,
    /// in a chosen folder, without touching the originals
    Folder(PathBuf),
}

/// Restores the database copies. Returns (restored, skipped).
pub fn restore_databases(b: &Path, dest: &DbDest) -> Result<(usize, usize), String> {
    let _g = RUN.lock().unwrap_or_else(|e| e.into_inner());
    let m: Manifest = serde_json::from_slice(&std::fs::read(b.join("manifest.json")).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
    if m.databases.is_empty() {
        return Err(tr("This backup does not contain any databases.").into());
    }
    if matches!(dest, DbDest::Originals) && crate::merge::kpx_busy() {
        return Err(tr("Quit KeePassXC before restoring the databases.").into());
    }
    // the databases are in database.zip, or inside backup.zip in older backups
    let zip = if b.join(DB_ZIP).is_file() { b.join(DB_ZIP) } else { b.join(ZIP) };
    if !zip.is_file() {
        return Err(tr("The file with the database copies is missing.").into());
    }
    let x = config::file("restore-db.tmp");
    let _ = std::fs::remove_dir_all(&x);
    std::fs::create_dir_all(&x).map_err(|e| e.to_string())?;
    let r = (|| -> Result<(usize, usize), String> {
        let ok = std::process::Command::new("ditto").args(["-x", "-k"]).arg(&zip).arg(&x).status().map(|s| s.success()).unwrap_or(false);
        if !ok {
            return Err(tr("Cannot extract the databases zip.").into());
        }
        let (mut done, mut skipped) = (0, 0);
        let ts = chrono::Local::now().format("%Y%m%d-%H%M%S");
        for (orig, entry) in &m.databases {
            // only the name inside database/, never arbitrary paths from the manifest
            let Some(name) = entry.strip_prefix(&format!("{DB_DIR}/")).filter(|n| !n.contains('/') && !n.contains("..")) else {
                skipped += 1;
                continue;
            };
            // the destination path comes from the manifest: only .kdbx files with an absolute path and no ".."
            let op = Path::new(orig);
            let safe = op.is_absolute()
                && orig.to_lowercase().ends_with(".kdbx")
                && !op.components().any(|c| matches!(c, std::path::Component::ParentDir));
            if matches!(dest, DbDest::Originals) && !safe {
                skipped += 1;
                continue;
            }
            let Ok(data) = std::fs::read(x.join(DB_DIR).join(name)) else {
                skipped += 1;
                continue;
            };
            match dest {
                DbDest::Folder(dir) => {
                    // same name as the original; if it already exists (or two originals share a name) the name in the zip is used
                    let base = crate::scan::basename(orig);
                    let mut t = dir.join(&base);
                    if t.exists() {
                        t = dir.join(name);
                    }
                    if t.exists() || config::write_private(&t, &data).is_err() {
                        skipped += 1;
                        continue;
                    }
                }
                DbDest::Originals => {
                    let p = Path::new(orig);
                    if !p.parent().is_some_and(|d| d.is_dir()) {
                        skipped += 1;
                        continue;
                    }
                    if p.is_file() {
                        let stem = p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                        let stem = stem.strip_suffix(".kdbx").unwrap_or(&stem).to_string();
                        if std::fs::copy(p, p.with_file_name(format!("{stem}.before-restore-{ts}.old.kdbx"))).is_err() {
                            skipped += 1; // without a safety copy nothing is overwritten
                            continue;
                        }
                    }
                    if std::fs::write(p, &data).is_err() {
                        skipped += 1;
                        continue;
                    }
                }
            }
            done += 1;
        }
        Ok((done, skipped))
    })();
    let _ = std::fs::remove_dir_all(&x);
    if let Ok((d, s)) = &r {
        config::log(&format!("database restore from backup {}: {d} restored, {s} skipped", b.display()));
    }
    r
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn backup_and_retention() {
        let dir = std::env::temp_dir().join(format!("kpxl-bk-{}", std::process::id()));
        let bk = dir.join("bk");
        std::fs::create_dir_all(&bk).unwrap();
        std::fs::create_dir_all(bk.join("not-mine")).unwrap(); // must not be touched
        std::env::set_var("HOME", &dir);
        std::env::set_var("KPXL_NO_MDFIND", "1");
        std::env::set_var("KPXL_E2E", "1");
        config::ensure_sup();
        std::fs::write(config::file(config::VAULT), b"vault-1").unwrap();
        // two identical databases (copied once), a different one and an excluded one
        let (a, b, c, x) = (dir.join("a.kdbx"), dir.join("b.kdbx"), dir.join("c.kdbx"), dir.join("x.kdbx"));
        for (f, d) in [(&a, "one"), (&b, "one"), (&c, "two"), (&x, "three")] {
            std::fs::write(f, d).unwrap();
        }
        config::write_lines(config::LIST, &[a, b, c, x.clone()].map(|p| p.to_string_lossy().into_owned()));
        let mut ex: config::Dict<i64> = Default::default();
        ex.insert(x.to_string_lossy().into_owned(), 1);
        config::save_dict(config::EXCL_F, &ex);
        save_settings(&Settings { dir: Some(bk.to_string_lossy().into()), keep: 3, days: 0, auto: true });
        for _ in 0..5 {
            run("test").unwrap().unwrap();
        }
        let l = list(&bk.to_string_lossy());
        assert_eq!(l.len(), 3);
        assert!(l.iter().all(|b| b.has_vault));
        // zipped: the folder only holds backup.zip, database.zip and manifest.json
        let mut inside: Vec<String> = std::fs::read_dir(&l[0].path).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
        inside.sort();
        assert_eq!(inside, vec![ZIP.to_string(), DB_ZIP.to_string(), "manifest.json".to_string()]);
        let o = std::process::Command::new("unzip").arg("-Z1").arg(l[0].path.join(ZIP)).output().unwrap();
        assert!(String::from_utf8_lossy(&o.stdout).lines().any(|x| x == config::VAULT));
        assert!(!String::from_utf8_lossy(&o.stdout).lines().any(|x| x.starts_with("database/")), "the databases are in the second zip");
        let o = std::process::Command::new("unzip").arg("-Z1").arg(l[0].path.join(DB_ZIP)).output().unwrap();
        let names: Vec<String> = String::from_utf8_lossy(&o.stdout).lines().filter(|x| x.starts_with("database/") && !x.ends_with('/')).map(String::from).collect();
        assert_eq!(names.len(), 2, "{names:?}");
        let m: Manifest = serde_json::from_slice(&std::fs::read(l[0].path.join("manifest.json")).unwrap()).unwrap();
        assert_eq!(m.databases.len(), 3);
        assert!(bk.join("not-mine").is_dir());
        std::fs::write(config::file(config::VAULT), b"vault-2").unwrap();
        // restoring the databases: at the original paths (with a safety copy) and into a folder
        let (a, c) = (dir.join("a.kdbx"), dir.join("c.kdbx"));
        std::fs::write(&a, "modified").unwrap();
        std::fs::remove_file(&c).unwrap();
        let (n, sk) = restore_databases(&l[0].path, &DbDest::Originals).unwrap();
        assert_eq!((n, sk), (3, 0));
        assert_eq!(std::fs::read(&a).unwrap(), b"one");
        assert_eq!(std::fs::read(&c).unwrap(), b"two");
        assert!(std::fs::read_dir(&dir).unwrap().flatten().any(|e| e.file_name().to_string_lossy().starts_with("a.before-restore-")));
        // unsafe path in the manifest: skipped (here no valid absolute .kdbx file → "../x.txt")
        let mf = l[0].path.join("manifest.json");
        let orig_mf = std::fs::read(&mf).unwrap();
        std::fs::write(&mf, String::from_utf8_lossy(&orig_mf).replace(&a.to_string_lossy().into_owned(), "/tmp/../tmp/x.txt")).unwrap();
        let (n2, sk2) = restore_databases(&l[0].path, &DbDest::Originals).unwrap();
        assert!(sk2 >= 1 && n2 + sk2 == 3, "{n2} {sk2}");
        assert!(!Path::new("/tmp/x.txt").exists());
        std::fs::write(&mf, orig_mf).unwrap();
        let out = dir.join("outside");
        std::fs::create_dir_all(&out).unwrap();
        assert_eq!(restore_databases(&l[0].path, &DbDest::Folder(out.clone())).unwrap().0, 3);
        assert_eq!(std::fs::read_dir(&out).unwrap().count(), 3);
        restore(&l[0].path).unwrap();
        assert_eq!(std::fs::read(config::file(config::VAULT)).unwrap(), b"vault-1");
        assert!(is_backup_name("2026-12-19_13-45-01") && is_backup_name("2026-12-19_13-45-01-2") && !is_backup_name("not-mine"));
        std::fs::remove_dir_all(dir).ok();
    }
}

/// Restore test: extracts the backup into a temporary folder, checks that the state files can be read
/// and that `vault.kdbx` opens (with `open_vault`). The result is kept in `verify.json` in the backup folder.
pub fn verify(b: &Path, open_vault: impl Fn(&Path) -> Result<usize, String>) -> Result<String, String> {
    let _g = RUN.lock().unwrap_or_else(|e| e.into_inner());
    let x = config::file("verify.tmp");
    let _ = std::fs::remove_dir_all(&x);
    std::fs::create_dir_all(&x).map_err(|e| e.to_string())?;
    let r = (|| -> Result<String, String> {
        let m: Manifest = serde_json::from_slice(&std::fs::read(b.join("manifest.json")).map_err(|e| format!("manifest: {e}"))?).map_err(|e| format!("manifest: {e}"))?;
        let dir = if b.join(ZIP).is_file() {
            let ok = std::process::Command::new("ditto").args(["-x", "-k"]).arg(b.join(ZIP)).arg(&x).status().map(|s| s.success()).unwrap_or(false);
            if !ok {
                return Err(tr("the zip cannot be extracted").into());
            }
            if b.join(DB_ZIP).is_file() {
                let ok = std::process::Command::new("ditto").args(["-x", "-k"]).arg(b.join(DB_ZIP)).arg(&x).status().map(|s| s.success()).unwrap_or(false);
                if !ok {
                    return Err(tr("the databases zip cannot be extracted").into());
                }
            }
            x.clone()
        } else {
            b.to_path_buf()
        };
        for f in &m.files {
            let p = dir.join(f);
            let data = std::fs::read(&p).map_err(|_| tf!("{} is missing", f))?;
            if f.ends_with(".json") && serde_json::from_slice::<serde_json::Value>(&data).is_err() {
                return Err(tf!("{} is not readable", f));
            }
        }
        for (orig, entry) in &m.databases {
            if !dir.join(entry).is_file() {
                return Err(tf!("the copy of {} is missing", crate::scan::basename(orig)));
            }
        }
        if m.files.iter().any(|f| f == config::VAULT) {
            let n = open_vault(&dir.join(config::VAULT))?;
            Ok(tf!("vault opened, {} passwords; {} files", n, m.files.len()))
        } else {
            Ok(tf!("{} files, no vault", m.files.len()))
        }
    })();
    let _ = std::fs::remove_dir_all(&x);
    let c = Check { when: now(), ok: r.is_ok(), detail: r.clone().unwrap_or_else(|e| e) };
    let _ = config::write_private(&b.join(CHECK), &serde_json::to_vec_pretty(&c).unwrap());
    config::log(&format!("backup check {}: {}", b.display(), c.detail));
    r
}
