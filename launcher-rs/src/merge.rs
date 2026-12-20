//! Merging two KeePass databases with keepassxc-cli (same algorithm as KeePassXC, attachments included).
//! - Full: `keepassxc-cli merge` (adds missing entries, updates older ones, handles history).
//! - Missing only: exports the source to XML, keeps only the entries missing from the target, imports them into a
//!   temporary database and merges it: entries already in the target are not touched.
//! Before writing, a copy of the target is always made next to the file (`<name>.before-merge-<date>.old.kdbx`);
//! if the target no longer opens after the merge, the copy is put back.
//! - Transfer of chosen entries (`transfer`): like "missing only" but with new UUIDs, so the entry is always
//!   duplicated in the target; "move" then removes the entries from the source with `keepassxc-cli rm`.
//! The `keepass` library is not used for writing: when reading, it drops the attachment references of entries.
use crate::i18n::tr;
use crate::config;
use std::collections::HashSet;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use xmltree::{Element, XMLNode};
use zeroize::Zeroize;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Mode {
    Full,
    Missing,
}

pub fn cli() -> Option<String> {
    let mut c: Vec<String> = Vec::new();
    if let Some(app) = crate::ops::kpx_app() {
        c.push(format!("{app}/Contents/MacOS/keepassxc-cli"));
    }
    // then wherever it is installed on the PATH (Homebrew, MacPorts…), plus the usual Homebrew folders,
    // which an app started from the Finder does not have on its PATH
    if let Some(path) = std::env::var_os("PATH") {
        c.extend(std::env::split_paths(&path).map(|d| d.join("keepassxc-cli").to_string_lossy().into_owned()));
    }
    c.push("/opt/homebrew/bin/keepassxc-cli".into());
    c.push("/usr/local/bin/keepassxc-cli".into());
    c.push("/opt/local/bin/keepassxc-cli".into());
    c.into_iter().find(|p| Path::new(p).is_file())
}

/// Is KeePassXC running? In tests (`KPXL_E2E`) the check is skipped, to try things on temporary files.
pub(crate) fn kpx_busy() -> bool {
    #[cfg(test)]
    if std::env::var_os("KPXL_E2E").is_some() {
        return false;
    }
    crate::ops::kpx_running()
}

/// Runs keepassxc-cli passing `input` on stdin (the passwords, one per line). Ok(stdout) on success.
pub(crate) fn run(cli: &str, args: &[&str], mut input: String) -> Result<String, String> {
    let mut ch = Command::new(cli)
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| tf!("keepassxc-cli cannot be started: {}", e))?;
    if let Some(mut si) = ch.stdin.take() {
        let _ = si.write_all(input.as_bytes());
    }
    input.zeroize();
    let o = ch.wait_with_output().map_err(|e| e.to_string())?;
    if o.status.success() {
        Ok(String::from_utf8_lossy(&o.stdout).into_owned())
    } else {
        // stderr also contains password prompts: keep the last useful line
        let err = String::from_utf8_lossy(&o.stderr);
        let msg = err.lines().rev().map(str::trim).find(|l| !l.is_empty() && !l.ends_with(':')).unwrap_or(tr("unknown error"));
        Err(format!("keepassxc-cli: {msg}"))
    }
}

fn change_lines(out: &str) -> Vec<String> {
    out.lines().filter(|l| l.starts_with('\t')).map(|l| l.trim().to_string()).collect()
}

/// Preview of the full merge (`merge --dry-run`): the changes that would be applied to the target.
pub fn preview_full(target: &str, source: &str, pw_t: &str, pw_s: &str) -> Result<Vec<String>, String> {
    let cli = cli().ok_or(tr("keepassxc-cli not found (KeePassXC is required)."))?;
    let out = run(&cli, &["merge", "--dry-run", target, source], format!("{pw_t}\n{pw_s}\n"))?;
    Ok(change_lines(&out))
}

/// Safety copy of the target, next to the file, with the .old.kdbx suffix.
pub fn backup_copy(target: &str) -> Result<PathBuf, String> {
    let p = Path::new(target);
    let stem = p.file_name().map(|x| x.to_string_lossy().into_owned()).unwrap_or_default();
    let stem = stem.strip_suffix(".kdbx").unwrap_or(&stem).to_string();
    let ts = chrono::Local::now().format("%Y%m%d-%H%M%S");
    let dest = p.with_file_name(format!("{stem}.before-merge-{ts}.old.kdbx"));
    std::fs::copy(p, &dest).map_err(|e| tf!("Cannot make the safety copy: {}", e))?;
    Ok(dest)
}

/// UUID "8-4-4-4-12" as in KeePass XML (base64 of the 16 bytes).
pub fn uuid_b64(u: &str) -> Option<String> {
    use base64::Engine;
    let hex: String = u.chars().filter(|c| c.is_ascii_hexdigit()).collect();
    if hex.len() != 32 {
        return None;
    }
    let bytes: Vec<u8> = (0..16).filter_map(|i| u8::from_str_radix(&hex[i * 2..i * 2 + 2], 16).ok()).collect();
    (bytes.len() == 16).then(|| base64::engine::general_purpose::STANDARD.encode(bytes))
}

/// Inverse of `uuid_b64`: lowercase "8-4-4-4-12" UUID, as the `keepass` library writes it.
pub fn uuid_hyphen(b64: &str) -> Option<String> {
    use base64::Engine;
    let b = base64::engine::general_purpose::STANDARD.decode(b64.trim()).ok().filter(|b| b.len() == 16)?;
    let h: String = b.iter().map(|x| format!("{x:02x}")).collect();
    Some(format!("{}-{}-{}-{}-{}", &h[..8], &h[8..12], &h[12..16], &h[16..20], &h[20..]))
}

fn child_text(e: &Element, name: &str) -> String {
    e.get_child(name).and_then(|c| c.get_text()).map(|t| t.trim().to_string()).unwrap_or_default()
}

/// Random UUID (16 bytes, base64) as in KeePass XML.
fn random_uuid_b64() -> String {
    use base64::Engine;
    use rand::RngCore;
    let mut b = [0u8; 16];
    rand::thread_rng().fill_bytes(&mut b);
    base64::engine::general_purpose::STANDARD.encode(b)
}

/// Gives the entry (and the versions in its history) a new UUID.
fn set_uuid(e: &mut Element, new: &str) {
    if let Some(u) = e.get_mut_child("UUID") {
        u.children = vec![XMLNode::Text(new.to_string())];
    }
    if let Some(h) = e.get_mut_child("History") {
        for n in h.children.iter_mut() {
            if let XMLNode::Element(x) = n {
                if x.name == "Entry" {
                    set_uuid(x, new);
                }
            }
        }
    }
}

fn text_el(name: &str, text: &str) -> Element {
    let mut e = Element::new(name);
    e.children.push(XMLNode::Text(text.to_string()));
    e
}

/// A group element for the chosen destination: the target's own UUID and name, and old timestamps so that,
/// in the merge, the target's group (always newer) keeps its properties and its place.
fn dest_group(uuid: &str, name: &str) -> Element {
    const OLD: &str = "2000-01-01T00:00:00Z";
    let mut times = Element::new("Times");
    for k in ["CreationTime", "LastModificationTime", "LastAccessTime", "ExpiryTime", "LocationChanged"] {
        times.children.push(XMLNode::Element(text_el(k, OLD)));
    }
    times.children.push(XMLNode::Element(text_el("Expires", "False")));
    times.children.push(XMLNode::Element(text_el("UsageCount", "0")));
    let mut g = Element::new("Group");
    g.children.push(XMLNode::Element(text_el("UUID", uuid)));
    g.children.push(XMLNode::Element(text_el("Name", name)));
    g.children.push(XMLNode::Element(times));
    g
}

/// Moves all the entries of the (already filtered) root group into the destination group chain
/// (groups below the root, each with the target's UUID); the source's own groups are dropped.
fn place_in(root: &mut Element, chain: &[(String, String)]) {
    fn collect(g: &Element, out: &mut Vec<Element>) {
        for n in &g.children {
            if let XMLNode::Element(e) = n {
                match e.name.as_str() {
                    "Entry" => out.push(e.clone()),
                    "Group" => collect(e, out),
                    _ => {}
                }
            }
        }
    }
    let mut entries = Vec::new();
    collect(root, &mut entries);
    root.children.retain(|n| !matches!(n, XMLNode::Element(e) if e.name == "Entry" || e.name == tr("Group")));
    let mut inner: Option<Element> = None;
    for (uuid, name) in chain.iter().rev() {
        let mut g = dest_group(uuid, name);
        match inner.take() {
            Some(child) => g.children.push(XMLNode::Element(child)),
            None => g.children.extend(entries.drain(..).map(XMLNode::Element)),
        }
        inner = Some(g);
    }
    match inner {
        Some(g) => root.children.push(XMLNode::Element(g)),
        None => root.children.extend(entries.into_iter().map(XMLNode::Element)),
    }
}

/// A group of the target database that can receive entries: the chain of (UUID, name) from just below the root.
#[derive(Clone, Debug, PartialEq)]
pub struct GroupRef {
    pub chain: Vec<(String, String)>,
}
impl GroupRef {
    pub fn label(&self) -> String {
        self.chain.iter().map(|(_, n)| n.as_str()).collect::<Vec<_>>().join(" › ")
    }
    pub fn depth(&self) -> usize {
        self.chain.len().saturating_sub(1)
    }
}

/// Groups of an XML export (recycle bin left out), in document order. The root group is not listed:
/// "the root" is the first choice of the picker.
pub fn groups_of_xml(xml: &str) -> Result<Vec<GroupRef>, String> {
    let mut doc = Element::parse(xml.as_bytes()).map_err(|e| format!("invalid XML: {e}"))?;
    let recycle = doc.get_child("Meta").map(|m| child_text(m, "RecycleBinUUID")).unwrap_or_default();
    let mut out = Vec::new();
    fn walk(g: &Element, chain: &mut Vec<(String, String)>, recycle: &str, out: &mut Vec<GroupRef>) {
        for n in &g.children {
            if let XMLNode::Element(e) = n {
                if e.name == tr("Group") {
                    let uuid = child_text(e, "UUID");
                    if !recycle.is_empty() && uuid == recycle {
                        continue;
                    }
                    chain.push((uuid, child_text(e, tr("Name"))));
                    out.push(GroupRef { chain: chain.clone() });
                    walk(e, chain, recycle, out);
                    chain.pop();
                }
            }
        }
    }
    if let Some(root) = doc.get_child("Root").and_then(|r| r.get_child("Group")) {
        walk(root, &mut Vec::new(), &recycle, &mut out);
    }
    crate::kdb::wipe_tree(&mut doc); // the export holds every password in clear
    Ok(out)
}

/// Reads the groups of a database (through an XML export kept in memory only).
pub fn target_groups(target: &str, pw_t: &str) -> Result<Vec<GroupRef>, String> {
    let cli = cli().ok_or(tr("keepassxc-cli not found (KeePassXC is required)."))?;
    let mut xml = run(&cli, &["export", "-q", "-f", "xml", target], format!("{pw_t}\n"))?;
    let r = groups_of_xml(&xml);
    xml.zeroize();
    r
}

/// Filters the exported XML: keeps only the entries in `keep` (base64 UUIDs) and the groups that contain them;
/// drops the recycle bin and deleted objects (they must not propagate). Returns the XML and how many entries remain.
pub fn filter_xml(xml: &str, keep: &HashSet<String>, fresh: bool, dest: Option<&[(String, String)]>) -> Result<(String, usize), String> {
    let mut doc = Element::parse(xml.as_bytes()).map_err(|e| format!("invalid XML: {e}"))?;
    let recycle = doc.get_child("Meta").map(|m| child_text(m, "RecycleBinUUID")).unwrap_or_default();
    let root = doc.get_mut_child("Root").ok_or(tr("XML without Root"))?;
    while root.take_child("DeletedObjects").is_some() {}
    fn filt(g: &mut Element, keep: &HashSet<String>, recycle: &str, kept: &mut usize, fresh: bool) -> bool {
        g.children.retain_mut(|n| match n {
            XMLNode::Element(e) if e.name == "Entry" => {
                let ok = keep.contains(&child_text(e, "UUID"));
                if ok {
                    *kept += 1;
                    if fresh {
                        set_uuid(e, &random_uuid_b64());
                    }
                }
                ok
            }
            XMLNode::Element(e) if e.name == "Group" => {
                if !recycle.is_empty() && child_text(e, "UUID") == recycle {
                    return false;
                }
                filt(e, keep, recycle, kept, fresh)
            }
            _ => true,
        });
        g.children.iter().any(|n| matches!(n, XMLNode::Element(e) if e.name == "Entry" || e.name == tr("Group")))
    }
    let mut kept = 0;
    if let Some(g) = root.get_mut_child("Group") {
        filt(g, keep, &recycle, &mut kept, fresh);
        if let Some(chain) = dest {
            place_in(g, chain);
        }
    }
    let mut out = Vec::new();
    doc.write(&mut out).map_err(|e| e.to_string())?;
    Ok((String::from_utf8(out).map_err(|e| e.to_string())?, kept))
}

/// Runs the merge. `uuids` (only for Mode::Missing): UUIDs of the source entries to copy.
/// Returns the change lines (full) or the number of entries copied, and the safety copy.
pub fn apply(mode: Mode, target: &str, source: &str, pw_t: &str, pw_s: &str, uuids: &[String]) -> Result<(String, PathBuf), String> {
    let cli = cli().ok_or(tr("keepassxc-cli not found (KeePassXC is required)."))?;
    if kpx_busy() {
        return Err(tr("Quit KeePassXC before merging the databases.").into());
    }
    let backup = backup_copy(target)?;
    let res = match mode {
        Mode::Full => run(&cli, &["merge", target, source], format!("{pw_t}\n{pw_s}\n")).map(|o| {
            let n = change_lines(&o).len();
            tf!("{} changes applied", n)
        }),
        Mode::Missing => copy_missing(&cli, target, source, pw_t, pw_s, uuids, false, None).map(|n| tf!("{} entries copied", n)),
    };
    // the target must still open with its password, otherwise go back to the copy
    let ok = res.is_ok() && matches!(crate::kdb::verify(target, pw_t), Ok(true));
    if !ok {
        let _ = std::fs::copy(&backup, target);
        let e = res.err().unwrap_or_else(|| tr("the merged database does not open").into());
        config::log(&format!("merge cancelled on {}: {e}", Path::new(target).display()));
        return Err(tf!("Merge failed, the file was restored: {}", e));
    }
    config::log(&format!("merge {:?} into {} ({})", mode, Path::new(target).display(), res.as_ref().unwrap()));
    Ok((res.unwrap(), backup))
}

fn copy_missing(cli: &str, target: &str, source: &str, pw_t: &str, pw_s: &str, uuids: &[String], fresh: bool, dest: Option<&[(String, String)]>) -> Result<usize, String> {
    let keep: HashSet<String> = uuids.iter().filter_map(|u| uuid_b64(u)).collect();
    if keep.is_empty() {
        return Ok(0);
    }
    let mut xml = run(cli, &["export", "-q", "-f", "xml", source], format!("{pw_s}\n"))?;
    let filtered = filter_xml(&xml, &keep, fresh, dest);
    xml.zeroize();
    let (mut fx, kept) = filtered?;
    if kept == 0 {
        fx.zeroize();
        return Ok(0);
    }
    // private, unsynced folder; the XML (in clear) lives only for the time of the import
    let dir = config::file("merge.tmp");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    use std::os::unix::fs::PermissionsExt;
    let _ = std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o700));
    let (xp, tp) = (dir.join("entries.xml"), dir.join("entries.kdbx"));
    let r = (|| -> Result<usize, String> {
        config::write_private(&xp, fx.as_bytes()).map_err(|e| e.to_string())?;
        let imp = run(cli, &["import", "-q", "-p", &xp.to_string_lossy(), &tp.to_string_lossy()], format!("{pw_t}\n{pw_t}\n"));
        wipe(&xp);
        imp?;
        run(cli, &["merge", "-q", "-s", target, &tp.to_string_lossy()], format!("{pw_t}\n"))?;
        Ok(kept)
    })();
    fx.zeroize();
    wipe(&xp);
    let _ = std::fs::remove_dir_all(&dir);
    r
}

pub struct Transfer {
    pub copied: usize,
    pub moved: usize,
    /// safety copies made (target and possibly source)
    pub backups: Vec<PathBuf>,
}

/// `Group/Subgroup/Title` paths of the entries to remove from the source. Error (before writing
/// anything) if a path is ambiguous: a name with "/" or two entries with the same title in the same group.
pub(crate) fn remove_paths(source: &str, pw_s: &str, uuids: &[String]) -> Result<Vec<String>, String> {
    let ents = crate::kdb::entries(source, pw_s).map_err(|e| match e {
        crate::kdb::OpenErr::BadKey => tr("the source password is not valid").to_string(),
        crate::kdb::OpenErr::Other(e) => e,
    })?;
    let key = |e: &crate::kdb::Ent| -> Vec<String> { e.path.iter().filter(|x| !x.is_empty()).cloned().chain([e.title.clone()]).collect() };
    let mut out = Vec::new();
    for u in uuids {
        let e = ents.iter().find(|e| &e.uuid == u).ok_or(tr("an entry is no longer in the source: refresh the index and try again"))?;
        let k = key(e);
        if k.iter().any(|x| x.is_empty() || x.contains('/')) {
            return Err(tf!("\"{}\": the name (or a group) is empty or contains \"/\", so it cannot be moved safely. Use \"Copy\".", e.label()));
        }
        // a group with the same name as the entry, at the same level, would make the path ambiguous
        let group_clash = ents.iter().any(|x| {
            let g: Vec<&String> = x.path.iter().filter(|s| !s.is_empty()).collect();
            g.len() >= k.len() && g.iter().zip(&k).all(|(a, b)| *a == b)
        });
        if group_clash {
            return Err(tf!("\"{}\": the same group has a subgroup with the same name, so it cannot be moved safely. Use \"Copy\".", e.label()));
        }
        if ents.iter().filter(|x| key(x) == k).count() != 1 {
            return Err(tf!("\"{}\": the same group has another entry with the same title, so it cannot be moved safely. Use \"Copy\".", e.label()));
        }
        out.push(k.join("/"));
    }
    Ok(out)
}

/// Copies (and, with `remove`, moves) the entries `uuids` from `source` to `target`. Entries always arrive as new
/// (new UUID): if the target already has the same entry, the original stays as well.
/// With `remove`, entries are taken out of the source only after the target has been written and reopened; if
/// the removal fails the source goes back as it was (the copies stay in the target).
pub fn transfer(target: &str, source: &str, pw_t: &str, pw_s: &str, uuids: &[String], remove: bool, dest: Option<&[(String, String)]>) -> Result<Transfer, String> {
    let cli = cli().ok_or(tr("keepassxc-cli not found (KeePassXC is required)."))?;
    if kpx_busy() {
        return Err(tr("Quit KeePassXC before copying or moving the entries.").into());
    }
    let same = |a: &str, b: &str| a == b || matches!((std::fs::canonicalize(a), std::fs::canonicalize(b)), (Ok(x), Ok(y)) if x == y);
    if same(target, source) {
        return Err(tr("Source and target are the same database.").into());
    }
    let rm = if remove { remove_paths(source, pw_s, uuids)? } else { Vec::new() };
    let mut backups = vec![backup_copy(target)?];
    let res = copy_missing(&cli, target, source, pw_t, pw_s, uuids, true, dest);
    let ok = matches!(res, Ok(n) if n > 0) && matches!(crate::kdb::verify(target, pw_t), Ok(true));
    if !ok {
        let _ = std::fs::copy(&backups[0], target);
        let e = match res {
            Ok(0) => tr("no entry found in the source").to_string(),
            Ok(_) => tr("the target database does not open").to_string(),
            Err(e) => e,
        };
        config::log(&format!("transfer cancelled on {}: {e}", Path::new(target).display()));
        return Err(tf!("Copy failed, the target was restored: {}", e));
    }
    let copied = res.unwrap_or(0);
    let mut moved = 0;
    if remove {
        let sb = backup_copy(source)?;
        backups.push(sb.clone());
        let r = (|| -> Result<(), String> {
            for path in &rm {
                run(&cli, &["rm", "-q", source, path], format!("{pw_s}\n"))?;
                moved += 1;
            }
            matches!(crate::kdb::verify(source, pw_s), Ok(true)).then_some(()).ok_or_else(|| tr("the source no longer opens").to_string())
        })();
        if let Err(e) = r {
            let _ = std::fs::copy(&sb, source);
            config::log(&format!("move cancelled on {}: {e}", Path::new(source).display()));
            return Err(tf!("The entries were copied to {}, but not removed from the source (restored): {}", Path::new(target).file_name().map(|x| x.to_string_lossy().into_owned()).unwrap_or_default(), e));
        }
    }
    config::log(&format!("{} {copied} entries from {} to {}", if remove { "moved" } else { "copied" }, Path::new(source).display(), Path::new(target).display()));
    Ok(Transfer { copied, moved, backups })
}

/// Overwrites with zeros and deletes.
fn wipe(p: &Path) {
    if let Ok(m) = std::fs::metadata(p) {
        let _ = std::fs::write(p, vec![0u8; m.len() as usize]);
        let _ = std::fs::remove_file(p);
    }
}

#[cfg(test)]
mod e2e {
    //! Real test with keepassxc-cli (KeePassXC must be closed):
    //! cargo test --release -- --ignored --test-threads=1 merge_e2e
    use super::*;
    fn cli_ok(args: &[&str], input: &str) {
        run(&cli().unwrap(), args, input.to_string()).unwrap_or_else(|e| panic!("{args:?}: {e}"));
    }
    fn show(db: &str, entry: &str, attr: &str) -> String {
        run(&cli().unwrap(), &["show", "-q", "-s", db, entry, "-a", attr], "pwA\n".into()).map(|s| s.trim().to_string()).unwrap_or_default()
    }
    fn setup(d: &Path) -> (String, String) {
        let _ = std::fs::remove_dir_all(d);
        std::fs::create_dir_all(d).unwrap();
        config::ensure_sup();
        let (a, b) = (d.join("A.kdbx").to_string_lossy().into_owned(), d.join("B.kdbx").to_string_lossy().into_owned());
        cli_ok(&["db-create", "-q", "-p", &a], "pwA\npwA\n");
        cli_ok(&["mkdir", "-q", &a, "Work"], "pwA\n");
        cli_ok(&["add", "-q", "-u", "ugo", "-p", &a, "Work/Common"], "pwA\nold\n");
        std::fs::copy(&a, &b).unwrap();
        cli_ok(&["add", "-q", "-u", "ana", "-p", &b, "Work/OnlyInB"], "pwB\nsecretB\n".replace("pwB", "pwA").as_str());
        let att = d.join("att.txt");
        std::fs::write(&att, "attachment-test").unwrap();
        cli_ok(&["attachment-import", "-q", &b, "Work/OnlyInB", "doc.txt", &att.to_string_lossy()], "pwA\n");
        std::thread::sleep(std::time::Duration::from_secs(1));
        cli_ok(&["edit", "-q", "-p", &b, "Work/Common"], "pwA\nnew\n");
        // B with a different password than A
        cli_ok(&["db-edit", "-q", "--set-password", &b], "pwA\npwB\npwB\n");
        (a, b)
    }

    #[test]
    #[ignore]
    fn merge_e2e() {
        let d = std::env::temp_dir().join(format!("kpxl-merge-{}", std::process::id()));
        std::env::set_var("HOME", d.join("home"));
        std::fs::create_dir_all(d.join("home")).unwrap();
        config::ensure_sup();
        // missing only: OnlyInB arrives with its attachment, Common stays "old"
        let (a, b) = setup(&d);
        let ents = crate::kdb::entries(&b, "pwB").ok().unwrap();
        let missing: Vec<String> = ents.iter().filter(|e| e.title == "OnlyInB").map(|e| e.uuid.clone()).collect();
        let (msg, backup) = apply(Mode::Missing, &a, &b, "pwA", "pwB", &missing).unwrap();
        assert_eq!(msg, "1 entries copied");
        assert!(backup.is_file() && backup.to_string_lossy().ends_with(".old.kdbx"));
        assert_eq!(show(&a, "Work/Common", "Password"), "old");
        assert_eq!(show(&a, "Work/OnlyInB", "Password"), "secretB");
        let att = run(&cli().unwrap(), &["attachment-export", "-q", "--stdout", &a, "Work/OnlyInB", "doc.txt"], "pwA\n".into()).unwrap();
        assert_eq!(att.trim(), "attachment-test");
        assert!(!config::file("merge.tmp").exists(), "no temporary files in clear");
        // full: preview, then Common becomes "new"
        let (a, b) = setup(&d);
        let prev = preview_full(&a, &b, "pwA", "pwB").unwrap();
        assert_eq!(prev.len(), 2, "{prev:?}");
        apply(Mode::Full, &a, &b, "pwA", "pwB", &[]).unwrap();
        assert_eq!(show(&a, "Work/Common", "Password"), "new");
        assert_eq!(show(&a, "Work/OnlyInB", "Password"), "secretB");
        // fallback reader (XML export) matches the library reader
        let (a, b) = setup(&d);
        let (x, y) = (crate::kdb::entries_cli(&b, "pwB").unwrap(), crate::kdb::entries(&b, "pwB").ok().unwrap());
        let k = |v: &[crate::kdb::Ent]| {
            let mut r: Vec<_> = v.iter().map(|e| (e.uuid.clone(), e.path.clone(), e.title.clone(), e.user.clone(), e.vals.get("Password").cloned(), e.lm)).collect();
            r.sort();
            r
        };
        assert_eq!(k(&x), k(&y));
        assert!(!x.is_empty());
        let _ = a;
        // transfer: "Common" already exists in A → duplicated copy; then move "OnlyInB" with its attachment
        let (a, b) = setup(&d);
        let ents = crate::kdb::entries(&b, "pwB").ok().unwrap();
        let uu = |t: &str| ents.iter().filter(|e| e.title == t).map(|e| e.uuid.clone()).collect::<Vec<_>>();
        let t = transfer(&a, &b, "pwA", "pwB", &uu("Common"), false, None).unwrap();
        assert_eq!((t.copied, t.moved), (1, 0));
        let in_a = crate::kdb::entries(&a, "pwA").ok().unwrap();
        assert_eq!(in_a.iter().filter(|e| e.title == "Common").count(), 2, "entry duplicated");
        assert_eq!(crate::kdb::entries(&b, "pwB").ok().unwrap().iter().filter(|e| e.title == "Common").count(), 1, "source untouched");
        let t = transfer(&a, &b, "pwA", "pwB", &uu("OnlyInB"), true, None).unwrap();
        assert_eq!((t.copied, t.moved), (1, 1));
        assert!(!crate::kdb::entries(&b, "pwB").ok().unwrap().iter().any(|e| e.title == "OnlyInB"), "removed from the source");
        assert_eq!(show(&a, "Work/OnlyInB", "Password"), "secretB");
        let att = run(&cli().unwrap(), &["attachment-export", "-q", "--stdout", &a, "Work/OnlyInB", "doc.txt"], "pwA\n".into()).unwrap();
        assert_eq!(att.trim(), "attachment-test");
        assert!(!config::file("merge.tmp").exists());
        // transfer into a chosen group of the target: lands there, no group is created or changed
        let (a, b) = setup(&d);
        cli_ok(&["mkdir", "-q", &a, "Work/VPN"], "pwA\n");
        let groups = target_groups(&a, "pwA").unwrap();
        let vpn = groups.iter().find(|g| g.label() == "Work › VPN").expect("group listed").clone();
        assert_eq!(vpn.chain.len(), 2);
        let before = run(&cli().unwrap(), &["ls", "-R", "-f", "-q", &a], "pwA\n".into()).unwrap();
        let ents = crate::kdb::entries(&b, "pwB").ok().unwrap();
        let ids: Vec<String> = ents.iter().map(|e| e.uuid.clone()).collect(); // both entries of B, from different places
        let t = transfer(&a, &b, "pwA", "pwB", &ids, false, Some(&vpn.chain)).unwrap();
        assert_eq!(t.copied, 2);
        assert_eq!(show(&a, "Work/VPN/OnlyInB", "Password"), "secretB");
        assert_eq!(show(&a, "Work/VPN/Common", "Password"), "new");
        let after = run(&cli().unwrap(), &["ls", "-R", "-f", "-q", &a], "pwA\n".into()).unwrap();
        let groups_of = |s: &str| s.lines().filter(|l| l.ends_with('/')).map(String::from).collect::<Vec<_>>();
        assert_eq!(groups_of(&before), groups_of(&after), "no group created or moved");
        // wrong password: error and file untouched
        let before = std::fs::read(&a).unwrap();
        assert!(apply(Mode::Full, &a, &b, "pwA", "wrong", &[]).is_err());
        assert_eq!(std::fs::read(&a).unwrap(), before);
        std::fs::remove_dir_all(&d).ok();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn uuid_conversion() {
        assert_eq!(uuid_b64("7f7e29f8-68be-45fc-a0eb-729070d41655").as_deref(), Some("f34p+Gi+Rfyg63KQcNQWVQ=="));
        assert!(uuid_b64("xyz").is_none());
        assert_eq!(uuid_hyphen("f34p+Gi+Rfyg63KQcNQWVQ==").as_deref(), Some("7f7e29f8-68be-45fc-a0eb-729070d41655"));
    }

    #[test]
    fn groups_and_placement() {
        let xml = r#"<?xml version="1.0"?><KeePassFile><Meta><RecycleBinUUID>Ymlu</RecycleBinUUID></Meta><Root>
<Group><UUID>cm9vdA==</UUID><Name>Root</Name>
  <Group><UUID>QQ==</UUID><Name>A</Name>
    <Group><UUID>Qg==</UUID><Name>B</Name><Entry><UUID>a2VlcA==</UUID></Entry></Group>
  </Group>
  <Group><UUID>Ymlu</UUID><Name>Recycle</Name></Group>
  <Entry><UUID>dmlh</UUID></Entry>
</Group></Root></KeePassFile>"#;
        let g = groups_of_xml(xml).unwrap();
        assert_eq!(g.iter().map(|x| x.label()).collect::<Vec<_>>(), vec!["A", "A › B"]);
        assert_eq!(g[1].chain, vec![("QQ==".to_string(), "A".to_string()), ("Qg==".to_string(), "B".to_string())]);
        assert_eq!(g[1].depth(), 1);
        // both entries (from different groups) end up inside A/B, with the target's UUIDs for A and B
        let keep: HashSet<String> = ["a2VlcA==".to_string(), "dmlh".to_string()].into();
        let (out, n) = filter_xml(xml, &keep, false, Some(&g[1].chain)).unwrap();
        assert_eq!(n, 2);
        let doc = Element::parse(out.as_bytes()).unwrap();
        let root = doc.get_child("Root").unwrap().get_child("Group").unwrap();
        assert!(root.children.iter().all(|c| !matches!(c, XMLNode::Element(e) if e.name == "Entry")), "nothing left in the root");
        let a = root.get_child("Group").unwrap();
        assert_eq!((child_text(a, "UUID"), child_text(a, "Name")), ("QQ==".into(), "A".into()));
        let b = a.get_child("Group").unwrap();
        assert_eq!(child_text(b, "UUID"), "Qg==");
        assert_eq!(b.children.iter().filter(|c| matches!(c, XMLNode::Element(e) if e.name == "Entry")).count(), 2);
        // empty chain = the root itself
        let (out, _) = filter_xml(xml, &keep, false, Some(&[])).unwrap();
        let doc = Element::parse(out.as_bytes()).unwrap();
        let root = doc.get_child("Root").unwrap().get_child("Group").unwrap();
        assert_eq!(root.children.iter().filter(|c| matches!(c, XMLNode::Element(e) if e.name == "Entry")).count(), 2);
        assert!(root.get_child("Group").is_none());
    }

    #[test]
    fn xml_filter_fresh_uuid() {
        let xml = r#"<?xml version="1.0"?><KeePassFile><Meta/><Root><Group><UUID>cm9vdA==</UUID><Name>Root</Name>
<Entry><UUID>a2VlcA==</UUID><History><Entry><UUID>a2VlcA==</UUID></Entry></History></Entry></Group></Root></KeePassFile>"#;
        let keep: HashSet<String> = ["a2VlcA==".to_string()].into();
        let (out, n) = filter_xml(xml, &keep, true, None).unwrap();
        assert_eq!(n, 1);
        assert!(!out.contains("a2VlcA=="), "{out}");
        assert!(out.contains("cm9vdA=="), "the group keeps its UUID");
        let doc = Element::parse(out.as_bytes()).unwrap();
        let g = doc.get_child("Root").unwrap().get_child("Group").unwrap();
        let e = g.get_child("Entry").unwrap();
        let u = child_text(e, "UUID");
        let h = child_text(e.get_child("History").unwrap().get_child("Entry").unwrap(), "UUID");
        assert_eq!(u, h);
        assert_eq!(u.len(), 24);
    }

    #[test]
    fn xml_filter_keeps_only_requested() {
        let xml = r#"<?xml version="1.0"?><KeePassFile><Meta><RecycleBinUUID>Ymlu</RecycleBinUUID></Meta><Root>
<Group><UUID>cm9vdA==</UUID><Name>Root</Name>
  <Group><UUID>Zw==</UUID><Name>Work</Name>
    <Entry><UUID>a2VlcA==</UUID><String><Key>Password</Key><Value Protected="True"> spaces </Value></String></Entry>
    <Entry><UUID>dmlh</UUID></Entry>
  </Group>
  <Group><UUID>dnVvdG8=</UUID><Name>Empty</Name><Entry><UUID>bm8=</UUID></Entry></Group>
  <Group><UUID>Ymlu</UUID><Name>Binned</Name><Entry><UUID>a2VlcA==</UUID></Entry></Group>
</Group><DeletedObjects><DeletedObject><UUID>eA==</UUID></DeletedObject></DeletedObjects></Root></KeePassFile>"#;
        let keep: HashSet<String> = ["a2VlcA==".to_string()].into();
        let (out, n) = filter_xml(xml, &keep, false, None).unwrap();
        assert_eq!(n, 1);
        assert!(out.contains("a2VlcA==") && out.contains("Work") && out.contains("> spaces <"));
        assert!(!out.contains("dmlh") && !out.contains("Empty") && !out.contains("Binned") && !out.contains("DeletedObjects"));
    }
}
