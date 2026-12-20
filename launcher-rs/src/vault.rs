//! Password vault: a KeePass database (KDBX 4) in the app folder, which KeePassXC can open as well.
//! "Database" group: one entry per managed .kdbx file.
//!   Title = file name, Password = database password, URL = file://path,
//!   "Percorso" field ("path" in Italian, kept so existing vaults keep working) = full path (the key the app uses to find the entry again).
//! Entries can be moved or edited in KeePassXC: the app finds them in any group through "Percorso".
//! Every change re-reads the file from disk, applies the change and saves it again: changes made in KeePassXC are not lost.
use crate::i18n::tr;
use crate::config::{self, LEGACY_VAULT, VAULT};
use keepass::config::{DatabaseConfig, KdfConfig};
use keepass::db::{Entry, Group, Value};
use keepass::error::{DatabaseKeyError, DatabaseOpenError};
use keepass::{Database, DatabaseKey};
use std::collections::BTreeMap;
use std::sync::Mutex;
use zeroize::{Zeroize, Zeroizing};

pub const FIELD_PATH: &str = "Percorso";
const GROUP: &str = "Database";
const ROOT: &str = "KeePassXC Launcher";

/// Serializes writes: every change is read-modify-save on the file.
static WRITE: Mutex<()> = Mutex::new(());

/// Blocks vault writes (e.g. while restoring a backup).
pub fn write_guard() -> std::sync::MutexGuard<'static, ()> {
    WRITE.lock().unwrap_or_else(|e| e.into_inner())
}

/// Note of the groups created by the app for wallets: only these are removed when they are left empty.
const CLIENT_GROUP_NOTE: &str = "Wallet group managed by KeePassXC Launcher.";
/// Notes written by earlier (pre-release) builds, still recognized.
const LEGACY_GROUP_NOTES: [&str; 2] = ["Client group managed by KeePassXC Launcher.", "Gruppo cliente gestito da KeePassXC Launcher."];

pub struct Vault {
    master: Option<Zeroizing<String>>,
    cache: BTreeMap<String, Zeroizing<String>>, // path -> password
}

fn db_config() -> DatabaseConfig {
    let mut c = DatabaseConfig::default();
    // like KeePassXC: Argon2id 64 MiB. The library default (Argon2d 1 GiB × 50) is too slow.
    c.kdf_config = KdfConfig::Argon2id { iterations: 10, memory: 64 * 1024 * 1024, parallelism: 4, version: kp_argon2::Version::Version13 };
    c
}

fn load(master: &str) -> Result<Database, String> {
    let data = std::fs::read(config::file(VAULT)).map_err(|e| tf!("Cannot read the vault: {}", e))?;
    match Database::parse(&data, DatabaseKey::new().with_password(master)) {
        Ok(d) => Ok(d),
        Err(DatabaseOpenError::Key(DatabaseKeyError::IncorrectKey)) => Err(tr("Wrong master password.").into()),
        Err(e) => Err(tf!("Vault not readable: {}", e)),
    }
}

fn save(db: &Database, master: &str) -> Result<(), String> {
    let mut buf = Vec::new();
    db.save(&mut buf, DatabaseKey::new().with_password(master)).map_err(|e| tf!("Cannot encrypt the vault: {}", e))?;
    config::write_private(&config::file(VAULT), &buf).map_err(|e| tf!("Cannot write the vault: {}", e))
}

fn field(e: &Entry, k: &str) -> Option<String> {
    match e.fields.get(k)? {
        Value::Unprotected(s) => Some(s.clone()),
        Value::Protected(p) => Some(String::from_utf8_lossy(p.unsecure()).into_owned()),
        Value::Bytes(_) => None,
    }
}

fn recycle_uuid(db: &Database) -> Option<String> {
    if db.meta.recyclebin_enabled == Some(true) { db.meta.recyclebin_uuid.map(|u| u.to_string()) } else { None }
}

fn walk<'a>(g: &'a Group, rb: &Option<String>, out: &mut Vec<&'a Entry>) {
    if rb.as_deref() == Some(g.uuid.to_string().as_str()) {
        return;
    }
    out.extend(g.entries.iter());
    for s in &g.groups {
        walk(s, rb, out);
    }
}

fn collect(db: &Database) -> BTreeMap<String, Zeroizing<String>> {
    let rb = recycle_uuid(db);
    let mut v = Vec::new();
    walk(&db.root, &rb, &mut v);
    v.into_iter()
        .filter_map(|e| {
            let p = field(e, FIELD_PATH)?;
            let pw = field(e, "Password").unwrap_or_default();
            (!p.is_empty()).then(|| (p, Zeroizing::new(pw)))
        })
        .collect()
}

/// Entry with that path (outside the trash), in any group.
fn find_mut<'a>(g: &'a mut Group, rb: &Option<String>, path: &str) -> Option<&'a mut Entry> {
    if rb.as_deref() == Some(g.uuid.to_string().as_str()) {
        return None;
    }
    if let Some(i) = g.entries.iter().position(|e| field(e, FIELD_PATH).as_deref() == Some(path)) {
        return Some(&mut g.entries[i]);
    }
    g.groups.iter_mut().find_map(|s| find_mut(s, rb, path))
}

fn remove_in(g: &mut Group, rb: &Option<String>, path: &str) -> bool {
    if rb.as_deref() == Some(g.uuid.to_string().as_str()) {
        return false;
    }
    let before = g.entries.len();
    g.entries.retain(|e| field(e, FIELD_PATH).as_deref() != Some(path));
    let mut gone = before != g.entries.len();
    for s in g.groups.iter_mut() {
        gone |= remove_in(s, rb, path);
    }
    gone
}

fn file_url(p: &str) -> String {
    let mut s = String::from("file://");
    for b in p.bytes() {
        if b.is_ascii_alphanumeric() || b"/-_.~".contains(&b) {
            s.push(b as char);
        } else {
            s.push_str(&format!("%{:02X}", b));
        }
    }
    s
}

fn fill(e: &mut Entry, path: &str, pw: &str) {
    let name = std::path::Path::new(path).file_name().map(|x| x.to_string_lossy().into_owned()).unwrap_or_else(|| path.into());
    let dir = crate::scan::pretty_dir(&crate::scan::dirname(path));
    e.fields.insert("Title".into(), Value::Unprotected(name));
    e.fields.insert("URL".into(), Value::Unprotected(file_url(path)));
    e.fields.insert(FIELD_PATH.into(), Value::Unprotected(path.into()));
    e.fields.insert("Notes".into(), Value::Unprotected(format!("Folder: {dir}\nManaged by KeePassXC Launcher.")));
    e.fields.insert("Password".into(), Value::Protected(pw.as_bytes().into()));
    e.fields.entry("UserName".into()).or_insert_with(|| Value::Unprotected(String::new()));
}

fn group_mut(db: &mut Database) -> &mut Group {
    let i = match db.root.groups.iter().position(|g| g.name == GROUP) {
        Some(i) => i,
        None => {
            db.root.groups.push(Group::new(GROUP));
            db.root.groups.len() - 1
        }
    };
    &mut db.root.groups[i]
}

/// Group "Database/<wallet node>" (created if missing). None = directly in "Database".
fn target_group<'a>(db: &'a mut Database, node: Option<&str>) -> &'a mut Group {
    let mut g = group_mut(db);
    if let Some(n) = node {
        for part in n.split('/').filter(|s| !s.is_empty()) {
            let i = match g.groups.iter().position(|x| x.name == part) {
                Some(i) => i,
                None => {
                    let mut ng = Group::new(part);
                    ng.notes = Some(CLIENT_GROUP_NOTE.into());
                    g.groups.push(ng);
                    g.groups.len() - 1
                }
            };
            g = &mut g.groups[i];
        }
    }
    g
}

fn take_entry(g: &mut Group, rb: &Option<String>, path: &str) -> Option<Entry> {
    if rb.as_deref() == Some(g.uuid.to_string().as_str()) {
        return None;
    }
    if let Some(i) = g.entries.iter().position(|e| field(e, FIELD_PATH).as_deref() == Some(path)) {
        return Some(g.entries.remove(i));
    }
    g.groups.iter_mut().find_map(|s| take_entry(s, rb, path))
}

/// Removes the empty groups under "Database" created by the app for a wallet that no longer exists.
/// Groups created by hand in KeePassXC (without the note) are never touched.
fn prune_empty(g: &mut Group, prefix: &str, nodes: &[String]) {
    for s in g.groups.iter_mut() {
        let p = if prefix.is_empty() { s.name.clone() } else { format!("{prefix}/{}", s.name) };
        prune_empty(s, &p, nodes);
    }
    g.groups.retain(|s| {
        let p = if prefix.is_empty() { s.name.clone() } else { format!("{prefix}/{}", s.name) };
        let ours = s.notes.as_deref().is_some_and(|n| n == CLIENT_GROUP_NOTE || LEGACY_GROUP_NOTES.contains(&n));
        !(ours && s.entries.is_empty() && s.groups.is_empty() && !nodes.contains(&p))
    });
}

fn upsert(db: &mut Database, path: &str, pw: &str, assign: &crate::config::Dict<String>) {
    let rb = recycle_uuid(db);
    if let Some(e) = find_mut(&mut db.root, &rb, path) {
        if field(e, "Password").as_deref() != Some(pw) {
            fill(e, path, pw);
            e.update_history();
        }
        return;
    }
    let mut e = Entry::new();
    fill(&mut e, path, pw);
    e.update_history();
    target_group(db, assign.get(path).map(String::as_str)).entries.push(e);
}

impl Vault {
    pub fn exists() -> bool {
        config::file(VAULT).is_file()
    }
    pub fn locked() -> Self {
        Vault { master: None, cache: BTreeMap::new() }
    }
    pub fn is_unlocked(&self) -> bool {
        self.master.is_some()
    }

    /// Creates the KDBX vault. If a vault from the old file format (vault.kpxv) exists with the same password, it is imported.
    pub fn create(master: &str) -> Result<Vault, String> {
        if master.chars().count() < 8 {
            return Err(tr("The master password must be at least 8 characters long.").into());
        }
        let _w = write_guard();
        if Vault::exists() {
            return Err(tr("The vault already exists.").into());
        }
        let mut db = Database::new(db_config());
        db.root.name = ROOT.into();
        db.meta.database_name = Some(ROOT.into());
        db.meta.generator = Some("KeePassXC Launcher".into());
        group_mut(&mut db);
        let legacy = legacy::read(master);
        if let Some(m) = &legacy {
            let assign = crate::clients::assignments();
            for (p, pw) in m {
                upsert(&mut db, p, pw, &assign);
            }
        }
        save(&db, master)?;
        crate::backup::touch();
        if let Some(m) = legacy {
            let _ = std::fs::rename(config::file(LEGACY_VAULT), config::file("vault.kpxv.migrated"));
            config::log(&format!("previous vault imported: {} passwords", m.len()));
        }
        Ok(Vault { master: Some(Zeroizing::new(master.into())), cache: collect(&db) })
    }

    pub fn open(master: &str) -> Result<Vault, String> {
        let db = load(master)?;
        Ok(Vault { master: Some(Zeroizing::new(master.into())), cache: collect(&db) })
    }

    pub fn check_master(master: &str) -> bool {
        load(master).is_ok()
    }

    pub fn lock(&mut self) {
        self.master = None;
        self.cache.clear(); // Zeroizing zeroes the values
    }

    pub fn has(&self, path: &str) -> bool {
        self.cache.contains_key(path)
    }
    pub fn get(&self, path: &str) -> Option<String> {
        self.cache.get(path).map(|s| s.to_string())
    }
    pub fn paths(&self) -> Vec<String> {
        self.cache.keys().cloned().collect()
    }
    pub fn count(&self) -> usize {
        self.cache.len()
    }
}

/// Re-reads the vault from disk, applies `f`, saves it and updates the cache. The vault lock is taken
/// only for a moment: the (slow) key derivation happens outside it.
fn modify<R>(v: &Mutex<Vault>, f: impl FnOnce(&mut Database) -> R) -> Result<R, String> {
    let _w = write_guard();
    let master = v.lock().unwrap().master.clone().ok_or(tr("Vault locked."))?;
    let mut db = load(&master)?;
    let r = f(&mut db);
    save(&db, &master)?;
    crate::backup::touch();
    let cache = collect(&db);
    let mut g = v.lock().unwrap();
    if g.is_unlocked() {
        g.cache = cache;
    }
    Ok(r)
}

/// Opens a vault.kdbx (e.g. extracted from a backup) with the master password in use.
/// Returns how many database entries it contains.
pub fn verify_file(v: &Mutex<Vault>, path: &std::path::Path) -> Result<usize, String> {
    let master = v.lock().unwrap().master.clone().ok_or(tr("vault locked"))?;
    let data = std::fs::read(path).map_err(|e| e.to_string())?;
    match Database::parse(&data, DatabaseKey::new().with_password(&master)) {
        Ok(db) => Ok(collect(&db).len()),
        Err(DatabaseOpenError::Key(DatabaseKeyError::IncorrectKey)) => Err(tr("the master password is different (backup from before a change?)").into()),
        Err(e) => Err(tf!("vault not readable: {}", e)),
    }
}

/// Moves the entries of the given files into their wallet's group (Database/<wallet>/…), as in clienti.json.
pub fn place(v: &Mutex<Vault>, paths: &[String]) -> Result<(), String> {
    let paths: Vec<String> = {
        let g = v.lock().unwrap();
        paths.iter().filter(|p| g.has(p)).cloned().collect()
    };
    if paths.is_empty() {
        return Ok(());
    }
    let assign = crate::clients::assignments();
    let nodes = crate::clients::nodes();
    modify(v, |db| {
        let rb = recycle_uuid(db);
        for p in &paths {
            if let Some(e) = take_entry(&mut db.root, &rb, p) {
                target_group(db, assign.get(p).map(String::as_str)).entries.push(e);
            }
        }
        prune_empty(group_mut(db), "", &nodes);
    })
}

pub fn set_many(v: &Mutex<Vault>, items: &[(String, String)]) -> Result<(), String> {
    if items.is_empty() {
        return Ok(());
    }
    let assign = crate::clients::assignments(); // read once, not for every entry
    modify(v, |db| {
        for (p, pw) in items {
            upsert(db, p, pw, &assign);
        }
    })
}

pub fn remove_many(v: &Mutex<Vault>, paths: &[String]) -> Result<usize, String> {
    modify(v, |db| {
        let rb = recycle_uuid(db);
        paths.iter().filter(|p| remove_in(&mut db.root, &rb, p)).count()
    })
}

pub fn rename(v: &Mutex<Vault>, old: &str, new: &str) -> Result<(), String> {
    if !v.lock().unwrap().has(old) {
        return Ok(());
    }
    modify(v, |db| {
        let rb = recycle_uuid(db);
        if let Some(e) = find_mut(&mut db.root, &rb, old) {
            let pw = field(e, "Password").unwrap_or_default();
            fill(e, new, &pw);
            e.update_history();
        }
    })
}

pub fn change_master(v: &Mutex<Vault>, new: &str) -> Result<(), String> {
    if new.chars().count() < 8 {
        return Err(tr("The master password must be at least 8 characters long.").into());
    }
    let _w = write_guard();
    let master = v.lock().unwrap().master.clone().ok_or(tr("Vault locked."))?;
    let db = load(&master)?;
    save(&db, new)?;
    crate::backup::touch();
    v.lock().unwrap().master = Some(Zeroizing::new(new.into()));
    Ok(())
}

/// Reads the old-format vault (vault.kpxv: Argon2id + XChaCha20-Poly1305), for migration only.
mod legacy {
    use super::*;
    use argon2::{Algorithm, Argon2, Params, Version};
    use chacha20poly1305::aead::{Aead, KeyInit, Payload};
    use chacha20poly1305::{XChaCha20Poly1305, XNonce};

    pub fn read(master: &str) -> Option<BTreeMap<String, String>> {
        let raw = std::fs::read(config::file(LEGACY_VAULT)).ok()?;
        const HDR: usize = 60;
        if raw.len() < HDR + 16 || &raw[..8] != b"KPXLV001" {
            return None;
        }
        let u = |i: usize| u32::from_le_bytes(raw[i..i + 4].try_into().unwrap());
        let (m, t, p) = (u(8), u(12), u(16));
        if m > 1 << 21 || t > 20 || p > 16 {
            return None;
        }
        let params = Params::new(m, t, p, Some(32)).ok()?;
        let mut key = Zeroizing::new([0u8; 32]);
        Argon2::new(Algorithm::Argon2id, Version::V0x13, params).hash_password_into(master.as_bytes(), &raw[20..36], &mut *key).ok()?;
        let c = XChaCha20Poly1305::new(key.as_slice().into());
        let mut plain = c.decrypt(XNonce::from_slice(&raw[36..60]), Payload { msg: &raw[HDR..], aad: &raw[..36] }).ok()?;
        let r = serde_json::from_slice(&plain).ok();
        plain.zeroize();
        r
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kdbx_vault_roundtrip() {
        let dir = std::env::temp_dir().join(format!("kpxl-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::env::set_var("HOME", &dir);
        config::ensure_sup();
        let v = Mutex::new(Vault::create("master-password").unwrap());
        set_many(&v, &[("/a/b c.kdbx".into(), "secret".into()), ("/x/y.kdbx".into(), "other".into())]).unwrap();
        set_many(&v, &[("/a/b c.kdbx".into(), "new".into())]).unwrap();
        rename(&v, "/x/y.kdbx", "/x/z.kdbx").unwrap();
        assert_eq!(remove_many(&v, &["/nobody".into()]).unwrap(), 0);
        assert!(Vault::open("wrong!!").is_err());
        let w = Vault::open("master-password").unwrap();
        assert_eq!(w.get("/a/b c.kdbx").as_deref(), Some("new"));
        assert_eq!(w.get("/x/z.kdbx").as_deref(), Some("other"));
        assert_eq!(w.count(), 2);
        // wallet tree mirrored in the KDBX groups
        let node = crate::clients::add(None, "A2A").and_then(|_| crate::clients::add(Some("A2A"), "Production")).unwrap();
        crate::clients::assign(&["/x/z.kdbx".into()], Some(&node));
        place(&v, &["/x/z.kdbx".into()]).unwrap();
        {
            let db = load("master-password").unwrap();
            let g = db.root.groups.iter().find(|g| g.name == GROUP).unwrap();
            let a2a = g.groups.iter().find(|g| g.name == "A2A").unwrap();
            let prod = a2a.groups.iter().find(|g| g.name == "Production").unwrap();
            assert_eq!(prod.entries.len(), 1);
            assert_eq!(g.entries.len(), 1);
        }
        modify(&v, |db| group_mut(db).groups.push(Group::new("Manual archive"))).unwrap();
        crate::clients::remove("A2A");
        place(&v, &["/x/z.kdbx".into()]).unwrap();
        {
            let db = load("master-password").unwrap();
            let g = db.root.groups.iter().find(|g| g.name == GROUP).unwrap();
            let names: Vec<&str> = g.groups.iter().map(|x| x.name.as_str()).collect();
            assert_eq!(names, vec!["Manual archive"], "only empty wallet groups are removed");
            assert_eq!(g.entries.len(), 2);
        }
        change_master(&v, "new-password").unwrap();
        assert!(!Vault::check_master("master-password"));
        assert!(Vault::check_master("new-password"));
        // the file is a standard KDBX: the same library that reads the user databases opens it
        let db = load("new-password").unwrap();
        assert_eq!(collect(&db).len(), 2);
        let raw = std::fs::read(config::file(VAULT)).unwrap();
        assert_eq!(&raw[..4], &[0x03, 0xD9, 0xA2, 0x9A]);
        assert!(!String::from_utf8_lossy(&raw).contains("secret"));
        std::fs::remove_dir_all(dir).ok();
    }
}

#[cfg(test)]
mod interop {
    use super::*;
    /// Creates a vault in $HOME without deleting it, to try it with keepassxc-cli.
    #[test]
    #[ignore]
    fn make_vault_for_cli() {
        config::ensure_sup();
        let v = Mutex::new(Vault::create("master-password").unwrap());
        set_many(&v, &[("/tmp/test one.kdbx".into(), "secret1".into()), ("/tmp/two.kdbx".into(), "secret2".into())]).unwrap();
    }
}
