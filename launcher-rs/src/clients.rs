//! Wallet tree: hierarchical nodes ("Wallet", "Wallet/Environment", …) and file assignment.
//! clienti.json     = list of nodes (paths with "/")
//! assegnazioni.json = path of the .kdbx -> node
use crate::i18n::tr;
use crate::config::{self, load_dict, save_dict, Dict};
use std::collections::BTreeSet;

pub const NODES: &str = "clienti.json";
pub const ASSIGN: &str = "assegnazioni.json";

pub fn nodes() -> Vec<String> {
    let v: Vec<String> = std::fs::read(config::file(NODES)).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
    let mut s: BTreeSet<String> = v.into_iter().collect();
    // every ancestor always exists
    for n in s.clone() {
        let parts: Vec<&str> = n.split('/').collect();
        for i in 1..parts.len() {
            s.insert(parts[..i].join("/"));
        }
    }
    let mut v: Vec<String> = s.into_iter().collect();
    v.sort_by_key(|n| n.to_lowercase());
    v
}
fn save_nodes(v: &[String]) {
    if let Ok(b) = serde_json::to_vec_pretty(v) {
        let _ = config::write_private(&config::file(NODES), &b);
    }
}
pub fn assignments() -> Dict<String> {
    load_dict(ASSIGN)
}
#[cfg(test)]
pub fn node_of(path: &str) -> Option<String> {
    assignments().get(path).cloned()
}

pub fn depth(node: &str) -> usize {
    node.matches('/').count()
}
pub fn leaf(node: &str) -> &str {
    node.rsplit('/').next().unwrap_or(node)
}
/// Is `file_node` inside `node` (or the same)?
pub fn within(file_node: &str, node: &str) -> bool {
    file_node == node || file_node.starts_with(&format!("{node}/"))
}

fn clean(name: &str) -> Result<String, String> {
    let n = name.split_whitespace().collect::<Vec<_>>().join(" ");
    if n.is_empty() {
        return Err(tr("Enter a name.").into());
    }
    if n.contains('/') {
        return Err(tr("The name cannot contain /.").into());
    }
    if n.chars().count() > 60 {
        return Err(tr("The name is too long (60 characters at most).").into());
    }
    Ok(n)
}

pub fn add(parent: Option<&str>, name: &str) -> Result<String, String> {
    let n = clean(name)?;
    let full = match parent {
        Some(p) => format!("{p}/{n}"),
        None => n,
    };
    let mut v = nodes();
    if v.iter().any(|x| x.eq_ignore_ascii_case(&full)) {
        return Err(tf!("Already exists: {}.", full));
    }
    v.push(full.clone());
    save_nodes(&v);
    Ok(full)
}

/// Renames a node (and all its descendants). Returns the new path.
pub fn rename(node: &str, name: &str) -> Result<String, String> {
    let n = clean(name)?;
    let new = match node.rsplit_once('/') {
        Some((parent, _)) => format!("{parent}/{n}"),
        None => n,
    };
    if new == node {
        return Ok(new);
    }
    let v = nodes();
    if v.iter().any(|x| x.eq_ignore_ascii_case(&new) && x != node) {
        return Err(tf!("Already exists: {}.", new));
    }
    let mv = |x: &str| if within(x, node) { format!("{new}{}", &x[node.len()..]) } else { x.to_string() };
    save_nodes(&v.iter().map(|x| mv(x)).collect::<Vec<_>>());
    let a: Dict<String> = assignments().into_iter().map(|(k, x)| (k, mv(&x))).collect();
    save_dict(ASSIGN, &a);
    Ok(new)
}

/// Deletes a node and its descendants; assigned files go back to "no wallet". Returns the freed files.
pub fn remove(node: &str) -> Vec<String> {
    let v: Vec<String> = nodes().into_iter().filter(|x| !within(x, node)).collect();
    save_nodes(&v);
    let a = assignments();
    let freed: Vec<String> = a.iter().filter(|(_, x)| within(x, node)).map(|(k, _)| k.clone()).collect();
    let keep: Dict<String> = a.into_iter().filter(|(_, x)| !within(x, node)).collect();
    save_dict(ASSIGN, &keep);
    freed
}

/// Assigns files to a node (None = no wallet).
pub fn assign(paths: &[String], node: Option<&str>) {
    let mut a = assignments();
    for p in paths {
        match node {
            Some(n) => {
                a.insert(p.clone(), n.to_string());
            }
            None => {
                a.remove(p);
            }
        }
    }
    save_dict(ASSIGN, &a);
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn tree_ops() {
        let dir = std::env::temp_dir().join(format!("kpxl-cli-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::env::set_var("HOME", &dir);
        config::ensure_sup();
        add(None, "A2A").unwrap();
        let prod = add(Some("A2A"), "Production").unwrap();
        assert!(add(None, "a2a").is_err());
        assign(&["/x.kdbx".into()], Some(&prod));
        assert_eq!(rename("A2A", "A2A Energia").unwrap(), "A2A Energia");
        assert_eq!(node_of("/x.kdbx").as_deref(), Some("A2A Energia/Production"));
        assert_eq!(nodes(), vec!["A2A Energia".to_string(), "A2A Energia/Production".to_string()]);
        assert_eq!(remove("A2A Energia"), vec!["/x.kdbx".to_string()]);
        assert!(nodes().is_empty() && node_of("/x.kdbx").is_none());
        std::fs::remove_dir_all(dir).ok();
    }
}

// ---------- automatic rules: folder -> wallet ----------
pub const RULES: &str = "regole_clienti.json";

#[derive(serde::Serialize, serde::Deserialize, Clone, Debug, PartialEq)]
pub struct Rule {
    pub folder: String,
    pub node: String,
}

pub fn rules() -> Vec<Rule> {
    std::fs::read(config::file(RULES)).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
}
pub fn save_rules(v: &[Rule]) {
    if let Ok(b) = serde_json::to_vec_pretty(v) {
        let _ = config::write_private(&config::file(RULES), &b);
    }
}

/// Rule for a file: the most specific folder wins.
pub fn rule_for<'a>(rules: &'a [Rule], path: &str) -> Option<&'a Rule> {
    rules
        .iter()
        .filter(|r| {
            let f = r.folder.trim_end_matches('/');
            !f.is_empty() && path.starts_with(&format!("{f}/"))
        })
        .max_by_key(|r| r.folder.len())
}

/// Applies the rules to files that still have no wallet (manual assignments are left alone).
pub fn apply_rules(paths: &[String]) -> Vec<String> {
    let rules = rules();
    if rules.is_empty() {
        return vec![];
    }
    let known: BTreeSet<String> = nodes().into_iter().collect();
    let mut a = assignments();
    let mut done = Vec::new();
    for p in paths {
        if a.contains_key(p) || p.to_lowercase().ends_with(".old.kdbx") {
            continue;
        }
        if let Some(r) = rule_for(&rules, p).filter(|r| known.contains(&r.node)) {
            a.insert(p.clone(), r.node.clone());
            done.push(p.clone());
        }
    }
    if !done.is_empty() {
        save_dict(ASSIGN, &a);
        config::log(&format!("wallet rules: {} files assigned", done.len()));
    }
    done
}

/// Common folder of the given files (to suggest a rule); None if too generic.
pub fn common_folder(paths: &[String]) -> Option<String> {
    let dirs: Vec<Vec<&str>> = paths.iter().map(|p| p.rsplit_once('/').map(|x| x.0).unwrap_or("").split('/').collect()).collect();
    let first = dirs.first()?;
    let mut n = first.len();
    for d in &dirs[1..] {
        n = n.min(first.iter().zip(d.iter()).take_while(|(a, b)| a == b).count());
    }
    let s = first[..n].join("/");
    (s.matches('/').count() >= 3).then_some(s)
}

#[cfg(test)]
mod rule_tests {
    use super::*;
    #[test]
    fn rules_pick_most_specific() {
        let r = vec![Rule { folder: "/a/b".into(), node: "X".into() }, Rule { folder: "/a/b/c/".into(), node: "Y".into() }];
        assert_eq!(rule_for(&r, "/a/b/c/d.kdbx").unwrap().node, "Y");
        assert_eq!(rule_for(&r, "/a/b/z.kdbx").unwrap().node, "X");
        assert!(rule_for(&r, "/a/bb/z.kdbx").is_none());
        assert_eq!(common_folder(&["/u/x/y/k/1.kdbx".into(), "/u/x/y/k/s/2.kdbx".into()]).as_deref(), Some("/u/x/y/k"));
    }
}
