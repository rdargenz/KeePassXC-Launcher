//! In-memory index of the entries of all databases with a password in the vault: search and password health.
//! Passwords are not kept: to recognize reused ones only a hash with a random per-session salt is stored
//! (never saved), plus a strength estimate computed on the spot.
use crate::i18n::tr;
use crate::kdb;
use rayon::prelude::*;
use sha2::{Digest, Sha256};
use std::collections::HashMap;

#[derive(Clone)]
pub struct Item {
    pub db: String,
    pub uuid: String,
    pub group: String,
    pub title: String,
    pub user: String,
    pub url: String,
    pub expires: Option<i64>,
    /// None = empty password
    pub pw_key: Option<[u8; 32]>,
    /// 0 (very weak) … 4 (strong), estimate
    pub strength: u8,
}

#[derive(Default)]
pub struct Index {
    pub items: Vec<Item>,
    pub dbs: usize,
    pub errors: Vec<(String, String)>,
    pub built: i64,
}

#[derive(Default)]
pub struct Health {
    /// groups of entries sharing the same password (at least 2)
    pub reused: Vec<Vec<usize>>,
    pub weak: Vec<usize>,
    pub empty: Vec<usize>,
    pub expired: Vec<usize>,
    pub expiring: Vec<usize>,
}

fn salt() -> &'static [u8; 32] {
    static S: std::sync::OnceLock<[u8; 32]> = std::sync::OnceLock::new();
    S.get_or_init(|| {
        use rand::RngCore;
        let mut b = [0u8; 32];
        rand::rngs::OsRng.fill_bytes(&mut b);
        b
    })
}

fn pw_key(pw: &str) -> [u8; 32] {
    let mut h = Sha256::new();
    h.update(salt());
    h.update(pw.as_bytes());
    h.finalize().into()
}

const COMMON: [&str; 24] = [
    "password", "passw0rd", "password1", "password123", "123456", "1234567", "12345678", "123456789", "1234567890", "qwerty", "qwerty123",
    "admin", "admin123", "welcome", "letmein", "changeme", "iloveyou", "abc123", "111111", "000000", "root", "toor", "test", "ciao",
];

/// Strength estimate 0–4 (length × character variety, penalties for repetition and common passwords).
pub fn strength(pw: &str) -> u8 {
    if pw.is_empty() {
        return 0;
    }
    let low = pw.to_lowercase();
    if COMMON.iter().any(|c| low == *c) {
        return 0;
    }
    let mut pool = 0u32;
    if pw.chars().any(|c| c.is_ascii_lowercase()) {
        pool += 26;
    }
    if pw.chars().any(|c| c.is_ascii_uppercase()) {
        pool += 26;
    }
    if pw.chars().any(|c| c.is_ascii_digit()) {
        pool += 10;
    }
    if pw.chars().any(|c| !c.is_ascii_alphanumeric()) {
        pool += 33;
    }
    let len = pw.chars().count() as f64;
    let uniq = pw.chars().collect::<std::collections::HashSet<_>>().len() as f64;
    let bits = (len * (pool.max(1) as f64).log2()).min(uniq * 8.0);
    match bits {
        b if b < 28.0 => 0,
        b if b < 40.0 => 1,
        b if b < 60.0 => 2,
        b if b < 80.0 => 3,
        _ => 4,
    }
}

/// Builds the index. `list`: (path, password) of the databases to read.
pub fn build(list: Vec<(String, String)>) -> Index {
    let pool = rayon::ThreadPoolBuilder::new().num_threads(2).build();
    let work = || {
        list.par_iter()
            .map(|(db, pw)| match kdb::entries(db, pw) {
                Ok(ents) => Ok(ents
                    .iter()
                    .map(|e| {
                        let pass = e.vals.get("Password").map(String::as_str).unwrap_or("");
                        Item {
                            db: db.clone(),
                            uuid: e.uuid.clone(),
                            group: e.path.iter().filter(|x| !x.is_empty()).cloned().collect::<Vec<_>>().join(" › "),
                            title: e.title.clone(),
                            user: e.user.clone(),
                            url: e.vals.get("URL").cloned().unwrap_or_default(),
                            expires: e.expires,
                            pw_key: (!pass.is_empty()).then(|| pw_key(pass)),
                            strength: strength(pass),
                        }
                    })
                    .collect::<Vec<_>>()),
                Err(kdb::OpenErr::BadKey) => Err((db.clone(), tr("saved password is not valid").to_string())),
                Err(kdb::OpenErr::Other(e)) => Err((db.clone(), e)),
            })
            .collect::<Vec<_>>()
    };
    let res = match pool {
        Ok(p) => p.install(work),
        Err(_) => work(),
    };
    let mut ix = Index { built: crate::config::now(), ..Default::default() };
    for r in res {
        match r {
            Ok(v) => {
                ix.dbs += 1;
                ix.items.extend(v);
            }
            Err(e) => {
                crate::config::log(&format!("index: {} not read: {}", e.0, e.1));
                ix.errors.push(e)
            }
        }
    }
    ix
}

pub fn health(ix: &Index) -> Health {
    let now = crate::config::now();
    let mut h = Health::default();
    let mut by: HashMap<[u8; 32], Vec<usize>> = HashMap::new();
    for (i, it) in ix.items.iter().enumerate() {
        match it.pw_key {
            None => h.empty.push(i),
            Some(k) => {
                by.entry(k).or_default().push(i);
                if it.strength <= 1 {
                    h.weak.push(i);
                }
            }
        }
        if let Some(t) = it.expires {
            if t <= now {
                h.expired.push(i);
            } else if t <= now + 30 * 86_400 {
                h.expiring.push(i);
            }
        }
    }
    h.reused = by.into_values().filter(|g| g.len() > 1).collect();
    h.reused.sort_by_key(|g| std::cmp::Reverse(g.len()));
    h
}

/// Search: every word must appear in title, user, URL, group or database name.
pub fn search(ix: &Index, q: &str, limit: usize) -> Vec<usize> {
    let words: Vec<String> = q.split_whitespace().map(|w| w.to_lowercase()).collect();
    if words.is_empty() {
        return vec![];
    }
    ix.items
        .iter()
        .enumerate()
        .filter(|(_, it)| {
            let hay = format!("{} {} {} {} {}", it.title, it.user, it.url, it.group, crate::scan::basename(&it.db)).to_lowercase();
            words.iter().all(|w| hay.contains(w))
        })
        .map(|(i, _)| i)
        .take(limit)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn strength_and_reuse() {
        assert_eq!(strength("password"), 0);
        assert_eq!(strength("aaaaaaaaaaaa"), 0);
        assert!(strength("abc12") <= 1);
        assert!(strength("V7#kq!Lp2@xZ9m") >= 3);
        let it = |pw: &str| Item {
            db: "/d.kdbx".into(),
            uuid: String::new(),
            group: String::new(),
            title: "t".into(),
            user: String::new(),
            url: String::new(),
            expires: Some(1),
            pw_key: (!pw.is_empty()).then(|| pw_key(pw)),
            strength: strength(pw),
        };
        let ix = Index { items: vec![it("Same-123!"), it("Same-123!"), it(""), it("different-XYZ-987")], ..Default::default() };
        let h = health(&ix);
        assert_eq!(h.reused, vec![vec![0, 1]]);
        assert_eq!(h.empty, vec![2]);
        assert_eq!(h.expired.len(), 4);
        assert_eq!(search(&ix, "d.kdbx t", 10).len(), 4);
    }
}
