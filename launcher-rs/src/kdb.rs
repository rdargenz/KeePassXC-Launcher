//! Reads KDBX databases directly in Rust (no keepassxc-cli needed).
use crate::i18n::tr;
use keepass::db::{Entry, Group, Value};
use keepass::error::{DatabaseKeyError, DatabaseOpenError};
use keepass::{Database, DatabaseKey};
use std::collections::BTreeMap;
use zeroize::Zeroize;

pub enum OpenErr {
    BadKey,
    Other(String),
}

pub fn open(path: &str, pw: &str) -> Result<Database, OpenErr> {
    let data = std::fs::read(path).map_err(|e| OpenErr::Other(e.to_string()))?;
    let key = DatabaseKey::new().with_password(pw);
    match Database::parse(&data, key) {
        Ok(d) => Ok(d),
        Err(DatabaseOpenError::Key(DatabaseKeyError::IncorrectKey)) => Err(OpenErr::BadKey),
        Err(e) => Err(OpenErr::Other(e.to_string())),
    }
}

/// Files the library cannot read but keepassxc-cli can: go straight to the CLI (avoids running the KDF twice).
static CLI_ONLY: std::sync::Mutex<Option<std::collections::HashSet<String>>> = std::sync::Mutex::new(None);
fn cli_only(path: &str) -> bool {
    CLI_ONLY.lock().unwrap().as_ref().is_some_and(|s| s.contains(path))
}
fn mark_cli_only(path: &str) {
    CLI_ONLY.lock().unwrap().get_or_insert_with(Default::default).insert(path.to_string());
}

/// Result of `keepassxc-cli ls`: Ok(true) opens; Ok(false) wrong password; Err anything else.
fn verify_cli(path: &str, pw: &str) -> Result<bool, String> {
    let cli = crate::merge::cli().ok_or(tr("keepassxc-cli not found"))?;
    match crate::merge::run(&cli, &["ls", "-q", path], format!("{pw}\n")) {
        Ok(_) => Ok(true),
        Err(e) if e.to_lowercase().contains("invalid credentials") => Ok(false),
        Err(e) => Err(e),
    }
}

/// true = the password opens the database; false = wrong password; Err = unreadable file.
pub fn verify(path: &str, pw: &str) -> Result<bool, String> {
    if cli_only(path) {
        return verify_cli(path, pw);
    }
    match open(path, pw) {
        Ok(_) => Ok(true),
        Err(OpenErr::BadKey) => Ok(false),
        // the library cannot read some valid files: check with keepassxc-cli
        Err(OpenErr::Other(e)) => {
            let r = verify_cli(path, pw).map_err(|e2| tf!("{}; keepassxc-cli too: {}", e, e2));
            if r.is_ok() {
                mark_cli_only(path);
            }
            r
        }
    }
}

/// Verifies several (path, password) pairs. At most 2 at a time: each open runs the database KDF
/// (often Argon2 with 64 MiB or more); without a limit, memory blows up when run in parallel.
pub fn verify_many(mut items: Vec<(String, String)>) -> Vec<(String, Result<bool, String>)> {
    use rayon::prelude::*;
    let out = {
        let run = || items.par_iter().map(|(p, pw)| (p.clone(), verify(p, pw))).collect();
        match rayon::ThreadPoolBuilder::new().num_threads(2).build() {
            Ok(pool) => pool.install(run),
            Err(_) => items.iter().map(|(p, pw)| (p.clone(), verify(p, pw))).collect(),
        }
    };
    for (_, pw) in items.iter_mut() {
        pw.zeroize();
    }
    out
}

pub const STD: [&str; 5] = ["Title", "UserName", "Password", "URL", "Notes"];
fn label_of(k: &str) -> &'static str {
    match k {
        "Title" => tr("title"),
        "UserName" => tr("user"),
        "Password" => "password",
        "URL" => "URL",
        _ => tr("notes"),
    }
}

#[derive(Clone)]
pub struct Ent {
    pub uuid: String,
    pub path: Vec<String>,
    pub vals: BTreeMap<String, String>,
    pub title: String,
    pub user: String,
    pub lm: i64,
    /// expiry (only if the entry has "expires" enabled)
    pub expires: Option<i64>,
}

impl Ent {
    pub fn label(&self) -> String {
        let mut p: Vec<String> = self.path.iter().filter(|x| !x.is_empty()).cloned().collect();
        p.push(if self.title.is_empty() { tr("(untitled)").into() } else { self.title.clone() });
        p.join(" › ")
    }
}

/// Every copy of an entry (including the clones made by the comparison) zeroes its values when dropped.
impl Drop for Ent {
    fn drop(&mut self) {
        for v in self.vals.values_mut() {
            v.zeroize();
        }
    }
}

fn val_str(v: &Value) -> String {
    match v {
        Value::Bytes(b) => String::from_utf8_lossy(b).into_owned(),
        Value::Unprotected(s) => s.clone(),
        Value::Protected(p) => String::from_utf8_lossy(p.unsecure()).into_owned(),
    }
}

fn walk(g: &Group, path: &mut Vec<String>, rb: Option<uuid_str::U>, out: &mut Vec<Ent>) {
    if let Some(r) = &rb {
        if g.uuid.to_string() == r.0 {
            return;
        }
    }
    for e in &g.entries {
        out.push(ent_of(e, path));
    }
    for s in &g.groups {
        path.push(s.name.clone());
        walk(s, path, rb.clone(), out);
        path.pop();
    }
}
mod uuid_str {
    #[derive(Clone)]
    pub struct U(pub String);
}

fn ent_of(e: &Entry, path: &[String]) -> Ent {
    let mut vals = BTreeMap::new();
    for (k, v) in &e.fields {
        vals.insert(k.clone(), val_str(v));
    }
    let lm = e.times.get_last_modification().map(|t| t.and_utc().timestamp()).unwrap_or(0);
    Ent {
        uuid: e.uuid.to_string(),
        path: path.to_vec(),
        title: vals.get("Title").cloned().unwrap_or_default(),
        user: vals.get("UserName").cloned().unwrap_or_default(),
        vals,
        lm,
        expires: if e.times.expires { e.get_expiry_time().map(|t| t.and_utc().timestamp()) } else { None },
    }
}

pub fn entries(path: &str, pw: &str) -> Result<Vec<Ent>, OpenErr> {
    let via_cli = |e: String| match entries_cli(path, pw) {
        Ok(v) => {
            mark_cli_only(path);
            Ok(v)
        }
        Err(e2) if e2.to_lowercase().contains("invalid credentials") => Err(OpenErr::BadKey),
        Err(e2) => Err(OpenErr::Other(if e.is_empty() { e2 } else { tf!("{}; keepassxc-cli too: {}", e, e2) })),
    };
    if cli_only(path) {
        return via_cli(String::new());
    }
    let db = match open(path, pw) {
        Ok(d) => d,
        // the library cannot read some valid files (e.g. "invalid digit found in string"): fall back to keepassxc-cli
        Err(OpenErr::Other(e)) => return via_cli(e),
        Err(e) => return Err(e),
    };
    let rb = if db.meta.recyclebin_enabled == Some(true) {
        db.meta.recyclebin_uuid.map(|u| uuid_str::U(u.to_string()))
    } else {
        None
    };
    let mut out = Vec::new();
    // the root has no useful name in the path: same as the original comparison
    walk(&db.root, &mut Vec::new(), rb, &mut out);
    Ok(out)
}

/// Zeroes all the text of an XML tree (an export holds every password in clear).
pub(crate) fn wipe_tree(e: &mut xmltree::Element) {
    for n in e.children.iter_mut() {
        match n {
            xmltree::XMLNode::Element(c) => wipe_tree(c),
            xmltree::XMLNode::Text(t) | xmltree::XMLNode::CData(t) => t.zeroize(),
            _ => {}
        }
    }
}

/// Fallback reader: keepassxc-cli XML export (in memory only, via stdout) and reading of the entries.
pub(crate) fn entries_cli(path: &str, pw: &str) -> Result<Vec<Ent>, String> {
    use xmltree::{Element, XMLNode};
    let cli = crate::merge::cli().ok_or(tr("keepassxc-cli not found"))?;
    let mut xml = crate::merge::run(&cli, &["export", "-q", "-f", "xml", path], format!("{pw}\n"))?;
    let doc = Element::parse(xml.as_bytes());
    xml.zeroize();
    let mut doc = doc.map_err(|e| format!("invalid XML: {e}"))?;
    let txt = |e: &Element, n: &str| e.get_child(n).and_then(|c| c.get_text()).map(|t| t.into_owned()).unwrap_or_default();
    let ts = |s: &str| chrono::DateTime::parse_from_rfc3339(s).map(|d| d.timestamp()).or_else(|_| chrono::NaiveDateTime::parse_from_str(s.trim_end_matches('Z'), "%Y-%m-%dT%H:%M:%S").map(|d| d.and_utc().timestamp())).unwrap_or(0);
    let meta = doc.get_child("Meta");
    let recycle = match meta {
        Some(m) if txt(m, "RecycleBinEnabled").eq_ignore_ascii_case("true") => txt(m, "RecycleBinUUID"),
        _ => String::new(),
    };
    fn walk(g: &Element, path: &mut Vec<String>, recycle: &str, out: &mut Vec<Ent>, txt: &dyn Fn(&Element, &str) -> String, ts: &dyn Fn(&str) -> i64) {
        for n in &g.children {
            let XMLNode::Element(e) = n else { continue };
            if e.name == "Entry" {
                let mut vals = BTreeMap::new();
                for s in e.children.iter().filter_map(|c| if let XMLNode::Element(x) = c { Some(x) } else { None }).filter(|x| x.name == "String") {
                    vals.insert(txt(s, "Key"), txt(s, "Value"));
                }
                let times = e.get_child("Times");
                let (lm, expires) = match times {
                    Some(t) => (ts(&txt(t, "LastModificationTime")), txt(t, "Expires").eq_ignore_ascii_case("true").then(|| ts(&txt(t, "ExpiryTime")))),
                    None => (0, None),
                };
                out.push(Ent {
                    uuid: crate::merge::uuid_hyphen(&txt(e, "UUID")).unwrap_or_default(),
                    path: path.clone(),
                    title: vals.get("Title").cloned().unwrap_or_default(),
                    user: vals.get("UserName").cloned().unwrap_or_default(),
                    vals,
                    lm,
                    expires,
                });
            } else if e.name == tr("Group") {
                if !recycle.is_empty() && txt(e, "UUID") == recycle {
                    continue;
                }
                path.push(txt(e, tr("Name")));
                walk(e, path, recycle, out, txt, ts);
                path.pop();
            }
        }
    }
    let mut out = Vec::new();
    if let Some(root) = doc.get_child("Root").and_then(|r| r.get_child("Group")) {
        walk(root, &mut Vec::new(), &recycle, &mut out, &txt, &ts);
    }
    wipe_tree(&mut doc);
    Ok(out)
}

// ---------- comparison ----------
#[derive(Clone)]
pub struct Diff {
    pub a: String,
    pub fields: Vec<String>,
    pub newer: char, // 'A', 'B' or ' '
}
#[derive(Clone)]
pub struct Listed {
    pub label: String,
    pub user: String,
    pub lm: i64,
}
#[derive(Clone)]
pub struct Side {
    pub name: String,
    pub entries: usize,
    pub lastchange: i64,
    pub mtime: i64,
}
#[derive(Clone)]
pub struct Compare {
    pub a: Side,
    pub b: Side,
    pub only_a: Vec<Listed>,
    pub only_b: Vec<Listed>,
    pub diffs: Vec<Diff>,
    pub same: usize,
    pub verdict: &'static str,
    /// UUIDs of all entries present only in A / only in B (to copy them with the merge)
    pub missing_a: Vec<String>,
    pub missing_b: Vec<String>,
}

pub fn diff(a: Vec<Ent>, b: Vec<Ent>) -> (Vec<(Ent, Ent)>, Vec<Ent>, Vec<Ent>) {
    let mut used = vec![false; b.len()];
    let mut by_uuid: BTreeMap<&str, usize> = BTreeMap::new();
    for (j, e) in b.iter().enumerate() {
        if !e.uuid.is_empty() {
            by_uuid.entry(e.uuid.as_str()).or_insert(j);
        }
    }
    let mut pairs: Vec<(usize, usize)> = Vec::new();
    let mut ua: Vec<usize> = Vec::new();
    for (i, e) in a.iter().enumerate() {
        match by_uuid.get(e.uuid.as_str()) {
            Some(&j) if !e.uuid.is_empty() && !used[j] => {
                used[j] = true;
                pairs.push((i, j));
            }
            _ => ua.push(i),
        }
    }
    type K = fn(&Ent) -> String;
    let k1: K = |e| format!("{}\x00{}\x00{}", e.path.join("/").to_lowercase(), e.title.to_lowercase(), e.user.to_lowercase());
    let k2: K = |e| format!("{}\x00{}", e.title.to_lowercase(), e.user.to_lowercase());
    for kf in [k1, k2] {
        let mut idx: BTreeMap<String, Vec<usize>> = BTreeMap::new();
        for (j, e) in b.iter().enumerate() {
            if !used[j] {
                idx.entry(kf(e)).or_default().push(j);
            }
        }
        let mut rest = Vec::new();
        for i in ua {
            match idx.get_mut(&kf(&a[i])).filter(|l| !l.is_empty()) {
                Some(l) => {
                    let j = l.remove(0);
                    used[j] = true;
                    pairs.push((i, j));
                }
                None => rest.push(i),
            }
        }
        ua = rest;
    }
    let pairs_e = pairs.iter().map(|&(i, j)| (a[i].clone(), b[j].clone())).collect();
    let only_a = ua.iter().map(|&i| a[i].clone()).collect();
    let only_b = (0..b.len()).filter(|&j| !used[j]).map(|j| b[j].clone()).collect();
    (pairs_e, only_a, only_b)
}

pub fn compare(name_a: &str, name_b: &str, mt: (i64, i64), a: Vec<Ent>, b: Vec<Ent>) -> Compare {
    let (na, nb) = (a.len(), b.len());
    let (la, lb) = (
        a.iter().map(|e| e.lm).max().unwrap_or(0),
        b.iter().map(|e| e.lm).max().unwrap_or(0),
    );
    let (pairs, ua, ub) = diff(a, b);
    let mut diffs = Vec::new();
    let mut same = 0;
    for (x, y) in &pairs {
        // the password is compared too: it stays inside the process and is never shown
        let mut fl: Vec<String> = STD
            .iter()
            .filter(|k| x.vals.get(**k).map(String::as_str).unwrap_or("") != y.vals.get(**k).map(String::as_str).unwrap_or(""))
            .map(|k| label_of(k).to_string())
            .collect();
        if x.path != y.path {
            fl.push(tr("group").into());
        }
        let other = |e: &Ent| -> BTreeMap<String, String> {
            e.vals.iter().filter(|(k, _)| !STD.contains(&k.as_str())).map(|(k, v)| (k.clone(), v.clone())).collect()
        };
        if other(x) != other(y) {
            fl.push(tr("other fields").into());
        }
        if fl.is_empty() {
            same += 1;
            continue;
        }
        let newer = if x.lm > y.lm { 'A' } else if y.lm > x.lm { 'B' } else { ' ' };
        diffs.push(Diff { a: x.label(), fields: fl, newer });
    }
    diffs.sort_by_key(|d| d.a.to_lowercase());
    let lst = |v: &[Ent]| -> Vec<Listed> {
        let mut o: Vec<Listed> = v.iter().map(|e| Listed { label: e.label(), user: e.user.clone(), lm: e.lm }).collect();
        o.sort_by_key(|l| l.label.to_lowercase());
        o.truncate(300);
        o
    };
    let (missing_a, missing_b) = (ua.iter().map(|e| e.uuid.clone()).collect(), ub.iter().map(|e| e.uuid.clone()).collect());
    let verdict = if ua.is_empty() && ub.is_empty() && diffs.is_empty() {
        "same"
    } else if ua.is_empty() && diffs.iter().all(|d| d.newer == 'B') {
        "keepB"
    } else if ub.is_empty() && diffs.iter().all(|d| d.newer == 'A') {
        "keepA"
    } else {
        "mixed"
    };
    Compare {
        a: Side { name: name_a.into(), entries: na, lastchange: la, mtime: mt.0 },
        b: Side { name: name_b.into(), entries: nb, lastchange: lb, mtime: mt.1 },
        only_a: lst(&ua),
        only_b: lst(&ub),
        diffs: diffs.into_iter().take(300).collect(),
        same,
        verdict,
        missing_a,
        missing_b,
    }
    // pairs, ua, ub and the originals passed to diff() are zeroed by Drop for Ent
}

#[cfg(test)]
mod tests {
    use super::*;
    use keepass::config::DatabaseConfig;
    use keepass::db::{Entry, Group, Value};

    fn make(path: &str, pw: &str, items: &[(&str, &str, &str)]) {
        let mut db = Database::new(DatabaseConfig::default());
        let mut g = Group::new("Work");
        for (t, u, p) in items {
            let mut e = Entry::new();
            e.fields.insert("Title".into(), Value::Unprotected(t.to_string()));
            e.fields.insert("UserName".into(), Value::Unprotected(u.to_string()));
            e.fields.insert("Password".into(), Value::Protected(p.as_bytes().into()));
            g.entries.push(e);
        }
        db.root.groups.push(g);
        let mut f = std::fs::File::create(path).unwrap();
        db.save(&mut f, DatabaseKey::new().with_password(pw)).unwrap();
    }

    #[test]
    fn verify_and_compare() {
        let d = std::env::temp_dir().join(format!("kpxl-kdb-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let (a, b) = (d.join("a.kdbx").to_string_lossy().into_owned(), d.join("b.kdbx").to_string_lossy().into_owned());
        make(&a, "pwA", &[("Mail", "ugo", "x1"), ("Bank", "ugo", "y1")]);
        make(&b, "pwB", &[("Mail", "ugo", "x2"), ("Cloud", "ugo", "z")]);
        assert_eq!(verify(&a, "pwA"), Ok(true));
        assert_eq!(verify(&a, "wrong"), Ok(false));
        let ea = entries(&a, "pwA").ok().unwrap();
        let eb = entries(&b, "pwB").ok().unwrap();
        assert_eq!(ea.len(), 2);
        let c = compare("a", "b", (0, 0), ea, eb);
        assert_eq!(c.only_a.len(), 1);
        assert_eq!(c.only_b.len(), 1);
        assert_eq!(c.diffs.len(), 1);
        assert_eq!(c.diffs[0].fields, vec!["password".to_string()]);
        assert_eq!(c.verdict, "mixed");
        std::fs::remove_dir_all(d).ok();
    }
}
