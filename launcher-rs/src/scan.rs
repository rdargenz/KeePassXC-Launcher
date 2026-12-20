//! Database discovery, file description and table rows.
use crate::i18n::tr;
use crate::config::{self, *};
use rayon::prelude::*;
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::Path;
use std::process::Command;
use walkdir::WalkDir;

/// Outlook's attachment folder. The Group Container name carries Microsoft's team identifier, which is the
/// same on every Mac; it is still looked up on disk so a different identifier does not break the check.
pub fn outlook() -> String {
    static O: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    O.get_or_init(|| {
        let gc = home().join("Library/Group Containers");
        std::fs::read_dir(&gc)
            .ok()
            .and_then(|rd| rd.flatten().map(|e| e.path()).find(|p| p.to_string_lossy().ends_with(".Office") && p.join("Outlook").is_dir()))
            .map(|p| p.join("Outlook"))
            .unwrap_or_else(|| gc.join("UBF8T346G9.Office/Outlook"))
            .to_string_lossy()
            .into_owned()
    })
    .clone()
}

/// `~/Library/CloudStorage/`, with the trailing slash.
fn cloud_root() -> String {
    format!("{}/Library/CloudStorage/", home().display())
}

/// Names of the folders in `~/Library/CloudStorage` (re-read at most once a minute).
fn cloud_dirs() -> Vec<String> {
    static C: std::sync::Mutex<Option<(std::time::Instant, Vec<String>)>> = std::sync::Mutex::new(None);
    let mut c = C.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((t, v)) = c.as_ref() {
        if t.elapsed().as_secs() < 60 {
            return v.clone();
        }
    }
    let v: Vec<String> = std::fs::read_dir(cloud_root())
        .map(|rd| rd.flatten().map(|e| e.file_name().to_string_lossy().into_owned()).filter(|n| !n.starts_with('.')).collect())
        .unwrap_or_default();
    *c = Some((std::time::Instant::now(), v.clone()));
    v
}

/// Is the CloudStorage folder `top` a OneDrive shared library (SharePoint / Teams)?
/// It does not depend on the language or on the organization name: macOS names them either
/// `OneDrive-<Org>-<Site>` (one folder per library) or `OneDrive-<SharedLibraries in the user's language>-<Org>`
/// (one container), and in both cases the account folder `OneDrive-<Org>` sits next to them.
fn shared_top(top: &str, siblings: &[String]) -> bool {
    let Some(x) = top.strip_prefix("OneDrive-") else { return false };
    siblings.iter().filter_map(|n| n.strip_prefix("OneDrive-")).filter(|y| *y != x && !y.is_empty()).any(|y| {
        x.starts_with(&format!("{y}-")) || x.ends_with(&format!("-{y}"))
    }) || x.starts_with("SharedLibraries-")
}

/// Container of several shared libraries (`OneDrive-<SharedLibraries>-<Org>`): each library is a subfolder.
fn shared_container(top: &str, siblings: &[String]) -> bool {
    let Some(x) = top.strip_prefix("OneDrive-") else { return false };
    x.starts_with("SharedLibraries-") || siblings.iter().filter_map(|n| n.strip_prefix("OneDrive-")).any(|y| y != x && !y.is_empty() && x.ends_with(&format!("-{y}")))
}

/// Short label for a CloudStorage folder: "OneDrive", "OneDrive <Org>", "OneDrive shared <…>", "Google Drive"…
fn cloud_label(top: &str, siblings: &[String]) -> String {
    if let Some(x) = top.strip_prefix("OneDrive-") {
        return if x == "Personal" {
            "OneDrive".into()
        } else if shared_top(top, siblings) {
            tf!("OneDrive shared {}", x)
        } else {
            format!("OneDrive {x}")
        };
    }
    match top.split('-').next().unwrap_or(top) {
        "GoogleDrive" => "Google Drive".into(),
        "iCloudDrive" => "iCloud Drive".into(),
        p => p.to_string(),
    }
}

/// CloudStorage folder that contains `p`, if any.
fn cloud_top(p: &str) -> Option<String> {
    p.strip_prefix(&cloud_root()).map(|r| r.split('/').next().unwrap_or("").to_string()).filter(|t| !t.is_empty())
}

pub fn is_shared(p: &str) -> bool {
    cloud_top(p).is_some_and(|t| shared_top(&t, &cloud_dirs()))
}

fn icloud() -> String {
    format!("{}/Library/Mobile Documents/com~apple~CloudDocs", home().display())
}

pub fn location(p: &str) -> String {
    if p.starts_with(&outlook()) {
        "Outlook attachment".into()
    } else if is_shared(p) {
        "Shared".into()
    } else if let Some(r) = p.strip_prefix("/Volumes/") {
        format!("Volume {}", r.split('/').next().unwrap_or(""))
    } else if cloud_top(p).is_some_and(|t| t.starts_with("OneDrive")) {
        "OneDrive".into()
    } else if cloud_top(p).is_some() {
        "Cloud".into()
    } else if p.starts_with(&format!("{}/Library/Mobile Documents/", home().display())) {
        "iCloud".into()
    } else {
        "Mac".into()
    }
}

pub fn pretty_dir(d: &str) -> String {
    let h = home().display().to_string();
    if d.starts_with(&outlook()) {
        return tr("Outlook attachments (temporary copies)").into();
    }
    if let Some(r) = d.strip_prefix(&cloud_root()).or_else(|| (format!("{d}/") == cloud_root()).then_some("")) {
        let (top, rest) = r.split_once('/').unwrap_or((r, ""));
        if top.is_empty() {
            return "Cloud".into();
        }
        let label = cloud_label(top, &cloud_dirs());
        return if rest.is_empty() { label } else { format!("{label}/{rest}") };
    }
    let ic = icloud();
    if let Some(r) = d.strip_prefix(&ic) {
        return format!("iCloud Drive{r}");
    }
    if let Some(r) = d.strip_prefix(&h) {
        return format!("~{r}");
    }
    if let Some(r) = d.strip_prefix("/Volumes/") {
        return format!("Volume: {r}");
    }
    d.into()
}

pub fn dirname(p: &str) -> String {
    Path::new(p).parent().map(|x| x.to_string_lossy().into_owned()).unwrap_or_default()
}
pub fn basename(p: &str) -> String {
    Path::new(p).file_name().map(|x| x.to_string_lossy().into_owned()).unwrap_or_else(|| p.to_string())
}
pub fn short_name(base: &str) -> String {
    base.rsplit('\\').next().unwrap_or(base).to_string()
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Flag {
    Old,
    Backup,
    Copy,
    Dup,
    Mail,
    WinPath,
    Ident,
}
impl Flag {
    pub fn label(self) -> &'static str {
        match self {
            Flag::Old => tr("old"),
            Flag::Backup => "backup",
            Flag::Copy => tr("copy"),
            Flag::Dup => tr("duplicate name"),
            Flag::Mail => "Outlook",
            Flag::WinPath => tr("Windows path"),
            Flag::Ident => tr("identical"),
        }
    }
}

fn flags_for(p: &str, counts: &HashMap<String, usize>) -> Vec<Flag> {
    let name = basename(p);
    let low = name.to_lowercase();
    let dirs: Vec<String> = dirname(p).split('/').map(|s| s.to_lowercase()).collect();
    let mut f = Vec::new();
    let has_old_tok = {
        let b = low.as_bytes();
        low.ends_with(".old.kdbx")
            || low.starts_with("old") && b.get(3).map_or(false, |c| b" _.-".contains(c))
            || low.match_indices("old").any(|(i, _)| {
                i > 0 && b" _.-".contains(&b[i - 1]) && b.get(i + 3).map_or(false, |c| b" _.-".contains(c))
            })
    };
    if has_old_tok || dirs.iter().any(|d| d == "old") {
        f.push(Flag::Old);
    }
    if low.contains("backup") || dirs.iter().any(|d| d == "backup" || d == "bck") {
        f.push(Flag::Backup);
    }
    let copy_num = {
        // "(2)" or " 2.kdbx" / "_2.kdbx" / "-12.kdbx"
        let stem = low.strip_suffix(".kdbx").unwrap_or(&low);
        let paren = stem.rfind('(').map_or(false, |i| stem[i + 1..].strip_suffix(')').map_or(false, |n| !n.is_empty() && n.chars().all(|c| c.is_ascii_digit())));
        let tail = stem.rsplit_once([' ', '_', '-']).map_or(false, |(_, n)| (1..=2).contains(&n.len()) && n.chars().all(|c| c.is_ascii_digit()));
        paren || tail
    };
    let words = low.split(|c: char| !c.is_alphanumeric()).any(|w| w == "copia" || w == "copy");
    if words || copy_num {
        f.push(Flag::Copy);
    }
    if counts.get(&low).copied().unwrap_or(0) > 1 {
        f.push(Flag::Dup);
    }
    if p.starts_with(&outlook()) {
        f.push(Flag::Mail);
    }
    if name.contains('\\') {
        f.push(Flag::WinPath);
    }
    f
}

#[derive(Clone)]
pub struct Row {
    pub name: String,
    pub short: String,
    pub path: String,
    pub pretty: String,
    pub loc: String,
    pub size: u64,
    pub mtime: i64,
    pub pw: bool,
    pub flags: Vec<Flag>,
    pub twins: Vec<(String, String)>,
    /// paths of files with identical content (same sha256)
    pub twin_paths: Vec<String>,
    pub used: i64,
    pub alias: String,
    pub excl_file: bool,
    pub excl_dir: String,
}
impl Row {
    pub fn display(&self) -> &str {
        if self.alias.is_empty() { &self.short } else { &self.alias }
    }
    pub fn excluded(&self) -> bool {
        self.excl_file || !self.excl_dir.is_empty()
    }
}

fn candidates() -> BTreeSet<String> {
    let mut s: BTreeSet<String> = read_lines(LIST).into_iter().chain(read_lines(EXTRA)).collect();
    // KPXL_NO_MDFIND: tests only, so the user's real files are not touched
    #[cfg(test)]
    if std::env::var_os("KPXL_NO_MDFIND").is_some() {
        return s;
    }
    if let Ok(o) = Command::new("mdfind").arg("kMDItemFSName == '*.kdbx'c").output() {
        s.extend(String::from_utf8_lossy(&o.stdout).lines().map(String::from));
    }
    s
}

/// Excluded folder that contains `dir` (or equals it), if any. `xd` must be sorted by longest path first.
fn excl_dir_of(dir: &str, xd: &[String]) -> Option<String> {
    xd.iter().find(|x| dir == **x || dir.starts_with(&format!("{}/", x.trim_end_matches('/')))).cloned()
}

/// Paths of the `.kdbx` files known to the app (list, added and search) that exist and are not excluded.
/// The app's own vault is not part of it.
pub fn censiti() -> Vec<String> {
    let xf: Dict<i64> = load_dict(EXCL_F);
    let xd: Vec<String> = load_dict::<i64>(EXCL_D).into_keys().collect();
    let sup = crate::config::sup();
    candidates()
        .into_iter()
        .filter(|p| {
            p.to_lowercase().ends_with(".kdbx")
                && !p.contains("/.Trash")
                && !Path::new(p).starts_with(&sup)
                && Path::new(p).is_file()
                && !xf.contains_key(p)
                && excl_dir_of(&dirname(p), &xd).is_none()
        })
        .collect()
}

pub fn sha256_file(p: &str) -> Option<String> {
    use std::io::Read;
    let mut f = std::fs::File::open(p).ok()?;
    let mut h = Sha256::new();
    let mut buf = [0u8; 65536];
    loop {
        let n = f.read(&mut buf).ok()?;
        if n == 0 {
            break;
        }
        h.update(&buf[..n]);
    }
    Some(h.finalize().iter().map(|b| format!("{:02x}", b)).collect())
}

pub type HashCache = std::sync::Mutex<HashMap<(String, u64, i64), Option<String>>>;

pub fn collect(has_pw: &dyn Fn(&str) -> bool, cache: &HashCache) -> Vec<Row> {
    let paths: Vec<String> = candidates()
        .into_iter()
        .filter(|p| p.to_lowercase().ends_with(".kdbx") && !p.contains("/.Trash") && Path::new(p).is_file())
        .collect();
    let mut counts: HashMap<String, usize> = HashMap::new();
    for p in &paths {
        *counts.entry(basename(p).to_lowercase()).or_default() += 1;
    }
    let infos: Vec<(String, u64, i64)> = paths
        .iter()
        .filter_map(|p| {
            let m = std::fs::metadata(p).ok()?;
            let mt = m.modified().ok()?.duration_since(std::time::UNIX_EPOCH).ok()?.as_secs() as i64;
            Some((p.clone(), m.len(), mt))
        })
        .collect();
    let mut by_size: BTreeMap<u64, Vec<&(String, u64, i64)>> = BTreeMap::new();
    for i in &infos {
        if i.1 > 0 {
            by_size.entry(i.1).or_default().push(i);
        }
    }
    let cand: Vec<&(String, u64, i64)> = by_size.values().filter(|g| g.len() > 1).flatten().copied().collect();
    let hashes: Vec<(String, Option<String>)> = cand
        .par_iter()
        .map(|(p, s, m)| {
            let key = (p.clone(), *s, *m);
            if let Some(v) = cache.lock().unwrap().get(&key) {
                return (p.clone(), v.clone());
            }
            let h = sha256_file(p);
            cache.lock().unwrap().insert(key, h.clone());
            (p.clone(), h)
        })
        .collect();
    let mut by_hash: HashMap<String, Vec<String>> = HashMap::new();
    for (p, h) in hashes {
        if let Some(h) = h {
            by_hash.entry(h).or_default().push(p);
        }
    }
    let mut twins: HashMap<String, Vec<String>> = HashMap::new();
    for g in by_hash.values().filter(|g| g.len() > 1) {
        for x in g {
            twins.insert(x.clone(), g.iter().filter(|q| *q != x).cloned().collect());
        }
    }
    let recent: Dict<i64> = load_dict(RECENT);
    let aliases: Dict<String> = load_dict(NAMES);
    let xf: Dict<i64> = load_dict(EXCL_F);
    let mut xd: Vec<String> = load_dict::<i64>(EXCL_D).into_keys().collect();
    xd.sort_by_key(|d| std::cmp::Reverse(d.len()));
    let mut rows: Vec<Row> = infos
        .iter()
        .map(|(p, size, mtime)| {
            let base = basename(p);
            let mut flags = flags_for(p, &counts);
            let tw: Vec<(String, String)> =
                twins.get(p).map(|v| v.iter().map(|q| (basename(q), pretty_dir(&dirname(q)))).collect()).unwrap_or_default();
            if !tw.is_empty() {
                flags.push(Flag::Ident);
            }
            let dir = dirname(p);
            let excl_dir = excl_dir_of(&dir, &xd).unwrap_or_default();
            Row {
                short: short_name(&base),
                name: base,
                path: p.clone(),
                pretty: pretty_dir(&dir),
                loc: location(p),
                size: *size,
                mtime: *mtime,
                pw: has_pw(p),
                flags,
                twins: tw,
                twin_paths: twins.get(p).cloned().unwrap_or_default(),
                used: recent.get(p).copied().unwrap_or(0),
                alias: aliases.get(p).cloned().unwrap_or_default(),
                excl_file: xf.contains_key(p),
                excl_dir,
            }
        })
        .collect();
    rows.sort_by_key(|r| (r.display().to_lowercase(), r.path.to_lowercase()));
    rows
}

// ---------- full search on cloud and volumes ----------
const PRUNE: [&str; 7] = [".Trash", ".Trashes", ".Spotlight-V100", ".fseventsd", ".git", "node_modules", ".DocumentRevisions-V100"];

fn scan_roots() -> Vec<(String, usize)> {
    let mut roots = Vec::new();
    let cs = home().join("Library/CloudStorage");
    if let Ok(rd) = std::fs::read_dir(&cs) {
        for e in rd.flatten() {
            let n = e.file_name().to_string_lossy().into_owned();
            if !n.starts_with('.') {
                roots.push((e.path().to_string_lossy().into_owned(), 14));
            }
        }
    }
    roots.push((icloud(), 14));
    if let Ok(rd) = std::fs::read_dir("/Volumes") {
        for e in rd.flatten() {
            roots.push((e.path().to_string_lossy().into_owned(), 8));
        }
    }
    roots.retain(|(r, _)| Path::new(r).is_dir() && !Path::new(r).is_symlink());
    roots
}

/// Finds all .kdbx files; `limit_secs` bounds the total time.
pub fn scan_all(limit_secs: u64) -> usize {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(limit_secs);
    let roots = scan_roots();
    let found: BTreeSet<String> = roots
        .par_iter()
        .flat_map(|(r, depth)| {
            let mut out = Vec::new();
            let it = WalkDir::new(r).max_depth(*depth).into_iter().filter_entry(|e| {
                !PRUNE.contains(&e.file_name().to_string_lossy().as_ref())
            });
            for e in it.flatten() {
                if std::time::Instant::now() > deadline {
                    break;
                }
                if e.file_type().is_file() && e.file_name().to_string_lossy().to_lowercase().ends_with(".kdbx") {
                    out.push(e.path().to_string_lossy().into_owned());
                }
            }
            out
        })
        .collect();
    let mut merged: BTreeSet<String> = read_lines(LIST).into_iter().filter(|x| Path::new(x).is_file()).collect();
    let n = found.len();
    merged.extend(found);
    write_lines(LIST, &merged.into_iter().collect::<Vec<_>>());
    config::log(&format!("search finished: {n} databases"));
    n
}

/// Is the volume/cloud folder that contains `p` reachable? (if not, the file has not "disappeared")
pub fn root_available(p: &str) -> bool {
    let cs = cloud_root();
    if let Some(rest) = p.strip_prefix(&cs) {
        let parts: Vec<&str> = rest.split('/').collect();
        let top = format!("{}{}", cs, parts[0]);
        match std::fs::read_dir(&top) {
            Ok(mut r) => {
                if r.next().is_none() {
                    return false;
                }
            }
            Err(_) => return false,
        }
        // a container of shared libraries: the library itself (first subfolder) must be there
        if shared_container(parts[0], &cloud_dirs()) && parts.len() > 2 {
            return Path::new(&format!("{}/{}", top, parts[1])).is_dir();
        }
        return true;
    }
    if let Some(rest) = p.strip_prefix("/Volumes/") {
        return rest.split('/').next().map_or(false, |v| Path::new(&format!("/Volumes/{v}")).is_dir());
    }
    true
}

// ---------- sync conflicts ----------
fn computer_name() -> String {
    static N: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    N.get_or_init(|| {
        Command::new("scutil").args(["--get", "ComputerName"]).output().ok().map(|o| String::from_utf8_lossy(&o.stdout).trim().to_lowercase()).unwrap_or_default()
    })
    .clone()
}

/// "Normalized" name to recognize copies and conflicts of the same database:
/// strips ".kdbx", " (2)", "-ComputerName", "conflitto/conflict" (Italian/English), "copia/copy" (Italian/English), ".old", merge dates.
pub fn base_key(name: &str) -> String {
    let mut s = name.to_lowercase();
    for suf in [".kdbx", ".old"] {
        if let Some(x) = s.strip_suffix(suf) {
            s = x.to_string();
        }
    }
    // backup copies made by the app (the Italian suffixes come from earlier versions of the app)
    for mark in [".before-merge-", ".before-restore-", ".prima-unione-", ".prima-ripristino-"] {
        if let Some(i) = s.find(mark) {
            s.truncate(i);
        }
    }
    loop {
        let before = s.clone();
        s = s.trim().trim_end_matches(['-', '_', ' ', '.']).to_string();
        if s.ends_with(')') {
            if let Some(i) = s.rfind('(') {
                if s[i + 1..s.len() - 1].chars().all(|c| c.is_ascii_digit()) {
                    s.truncate(i);
                }
            }
        }
        for w in ["in conflitto", "conflitto", "conflict", "copia", "copy"] {
            if let Some(x) = s.strip_suffix(w) {
                s = x.to_string();
            }
        }
        let cn = computer_name();
        if !cn.is_empty() {
            if let Some(x) = s.strip_suffix(&format!("-{cn}")) {
                s = x.to_string();
            }
        }
        if s == before {
            break;
        }
    }
    s
}

/// Groups of files with the same normalized name but different content (possible OneDrive conflicts).
pub fn conflicts(rows: &[Row]) -> Vec<Vec<usize>> {
    let mut by: BTreeMap<String, Vec<usize>> = BTreeMap::new();
    for (i, r) in rows.iter().enumerate() {
        if !r.excluded() && !r.name.to_lowercase().ends_with(".old.kdbx") {
            by.entry(base_key(&r.name)).or_default().push(i);
        }
    }
    by.into_values()
        .filter(|g| g.len() > 1 && g.iter().any(|&i| g.iter().any(|&j| i != j && !rows[i].twin_paths.contains(&rows[j].path))))
        .map(|mut g| {
            g.sort_by_key(|&i| std::cmp::Reverse(rows[i].mtime));
            g
        })
        .collect()
}

#[cfg(test)]
mod tests {
    #[test]
    fn cloud_folders() {
        use super::*;
        let sib: Vec<String> = ["OneDrive-Contoso", "OneDrive-Contoso-Finance", "OneDrive-Bibliothèques partagées-Contoso", "OneDrive-Personal", "GoogleDrive-a@b.c", "Dropbox"]
            .iter()
            .map(|s| s.to_string())
            .collect();
        assert!(!shared_top("OneDrive-Contoso", &sib));
        assert!(shared_top("OneDrive-Contoso-Finance", &sib), "one folder per library");
        assert!(shared_top("OneDrive-Bibliothèques partagées-Contoso", &sib), "localized container");
        assert!(shared_container("OneDrive-Bibliothèques partagées-Contoso", &sib));
        assert!(!shared_container("OneDrive-Contoso-Finance", &sib));
        assert!(!shared_top("OneDrive-Personal", &sib) && !shared_top("Dropbox", &sib));
        assert_eq!(cloud_label("OneDrive-Personal", &sib), "OneDrive");
        assert_eq!(cloud_label("OneDrive-Contoso", &sib), "OneDrive Contoso");
        assert_eq!(cloud_label("OneDrive-Contoso-Finance", &sib), "OneDrive shared Contoso-Finance");
        assert_eq!(cloud_label("GoogleDrive-a@b.c", &sib), "Google Drive");
        assert_eq!(cloud_label("Dropbox", &sib), "Dropbox");
    }

    #[test]
    fn base_keys() {
        use super::base_key;
        assert_eq!(base_key("ASP-COSENZA.kdbx"), "asp-cosenza");
        assert_eq!(base_key("ASP-COSENZA (2).kdbx"), "asp-cosenza");
        assert_eq!(base_key("ASP-COSENZA.before-merge-20261219-150000.old.kdbx"), "asp-cosenza");
        assert_eq!(base_key("vault.old.kdbx"), "vault");
        assert_eq!(base_key("Secrets - copia.kdbx"), "secrets");
        assert_eq!(base_key("Puglia-Cup conflict.kdbx"), "puglia-cup");
        assert_ne!(base_key("Puglia-Cup.kdbx"), base_key("Puglia.kdbx"));
    }
}
