//! Operations on files and on KeePassXC.
use crate::i18n::tr;
use crate::config::{self, *};
use crate::scan::*;
use crate::vault::Vault;
use std::io::Write;
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::Mutex;

pub type R<T> = Result<T, String>;

fn run(cmd: &str, args: &[&str], input: Option<&str>) -> (bool, String, String) {
    let mut c = Command::new(cmd);
    c.args(args).stdout(Stdio::piped()).stderr(Stdio::piped()).stdin(if input.is_some() { Stdio::piped() } else { Stdio::null() });
    let Ok(mut ch) = c.spawn() else { return (false, String::new(), tf!("{}: cannot start", cmd)) };
    if let (Some(i), Some(mut si)) = (input, ch.stdin.take()) {
        let _ = si.write_all(i.as_bytes());
    }
    match ch.wait_with_output() {
        Ok(o) => (o.status.success(), String::from_utf8_lossy(&o.stdout).into_owned(), String::from_utf8_lossy(&o.stderr).into_owned()),
        Err(e) => (false, String::new(), e.to_string()),
    }
}

// ---------- clipboard ----------
pub fn copy_clip(pw: &str) {
    let _ = Command::new("pbcopy").stdin(Stdio::piped()).spawn().and_then(|mut c| {
        if let Some(mut s) = c.stdin.take() {
            let _ = s.write_all(pw.as_bytes());
        }
        c.wait()
    });
}
pub fn clear_clip_if(pw: &str) {
    if let Ok(o) = Command::new("pbpaste").output() {
        if o.stdout == pw.as_bytes() {
            copy_clip("");
        }
    }
}

// ---------- KeePassXC ----------
pub fn kpx_app() -> Option<String> {
    for p in ["/Applications/KeePassXC.app".to_string(), format!("{}/Applications/KeePassXC.app", home().display())] {
        if Path::new(&p).is_dir() {
            return Some(p);
        }
    }
    let (_, out, _) = run("mdfind", &["kMDItemCFBundleIdentifier == 'org.keepassxc.keepassxc'"], None);
    out.lines().find(|l| l.ends_with(".app")).map(String::from)
}
pub fn kpx_running() -> bool {
    run("pgrep", &["-x", "KeePassXC"], None).0
}
pub fn quit_kpx() -> bool {
    run("osascript", &["-e", "tell application id \"org.keepassxc.keepassxc\" to quit"], None);
    for _ in 0..40 {
        if !kpx_running() {
            return true;
        }
        std::thread::sleep(std::time::Duration::from_millis(500));
    }
    false
}

pub enum OpenOutcome {
    Done(String),
    NeedsRestart,
    Stale(Vec<String>), // paths with a saved password that no longer opens the database
}

/// Opens the databases in KeePassXC. `given` = passwords typed by hand; `saved` = from the vault.
pub fn open_dbs(
    paths: &[String],
    given: &std::collections::HashMap<String, String>,
    saved: &std::collections::HashMap<String, String>,
    restart: bool,
    nounlock: bool,
    skip: &[String],
) -> R<OpenOutcome> {
    if paths.is_empty() {
        return Err(tr("No valid database selected.").into());
    }
    let app = kpx_app().ok_or(tr("KeePassXC not found in Applications."))?;
    let (mut unlock, mut pws, mut plain) = (Vec::new(), Vec::new(), Vec::new());
    if nounlock {
        plain = paths.to_vec();
    } else {
        let to_check: Vec<(String, String)> = paths
            .iter()
            .filter(|p| !given.contains_key(*p) && !skip.contains(p))
            .filter_map(|p| saved.get(p).map(|s| (p.clone(), s.clone())))
            .collect();
        let stale: Vec<String> =
            crate::kdb::verify_many(to_check).into_iter().filter(|(_, r)| matches!(r, Ok(false))).map(|(p, _)| p).collect();
        if !stale.is_empty() {
            return Ok(OpenOutcome::Stale(stale));
        }
        for p in paths {
            let pw = if skip.contains(p) { None } else { given.get(p).or_else(|| saved.get(p)) };
            match pw {
                Some(pw) => {
                    unlock.push(p.clone());
                    pws.push(pw.clone());
                }
                None => plain.push(p.clone()),
            }
        }
    }
    if !unlock.is_empty() && kpx_running() {
        if !restart {
            return Ok(OpenOutcome::NeedsRestart);
        }
        if !quit_kpx() {
            return Err(tr("KeePassXC did not quit, possibly because of unsaved changes. Close it and try again.").into());
        }
    }
    if !unlock.is_empty() {
        let mut ch = Command::new(format!("{app}/Contents/MacOS/KeePassXC"))
            .arg("--pw-stdin")
            .args(&unlock)
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|e| tf!("Cannot start KeePassXC ({}).", e))?;
        if let Some(mut si) = ch.stdin.take() {
            let s: String = pws.iter().map(|p| format!("{p}\n")).collect();
            let _ = si.write_all(s.as_bytes());
        }
        if !plain.is_empty() {
            for _ in 0..20 {
                if kpx_running() {
                    break;
                }
                std::thread::sleep(std::time::Duration::from_millis(500));
            }
            std::thread::sleep(std::time::Duration::from_secs(2));
        }
    }
    if !plain.is_empty() {
        let mut a = vec!["-a", app.as_str()];
        a.extend(plain.iter().map(String::as_str));
        run("open", &a, None);
    }
    run("osascript", &["-e", "tell application id \"org.keepassxc.keepassxc\" to activate"], None);
    mark_used(paths);
    let msg = if paths.len() == 1 {
        let n = basename(&paths[0]);
        if unlock.is_empty() { tf!("{} opened: enter the password in KeePassXC.", n) } else { tf!("{} opened and unlocked.", n) }
    } else {
        let mut parts = Vec::new();
        if !unlock.is_empty() {
            parts.push(tf!("{} unlocked", unlock.len()));
        }
        if !plain.is_empty() {
            parts.push(tf!("{} to unlock in KeePassXC", plain.len()));
        }
        tf!("Opened {} databases: {}.", paths.len(), parts.join(", "))
    };
    Ok(OpenOutcome::Done(msg))
}

fn mark_used(paths: &[String]) {
    let mut d: Dict<i64> = load_dict(RECENT);
    let now = now();
    for p in paths {
        d.insert(p.clone(), now);
    }
    let mut v: Vec<(String, i64)> = d.into_iter().collect();
    v.sort_by_key(|x| std::cmp::Reverse(x.1));
    v.truncate(200);
    save_dict(RECENT, &v.into_iter().collect());
    write_lines(LASTSEL, paths);
}
pub fn last_selection() -> Vec<String> {
    read_lines(LASTSEL).into_iter().filter(|p| Path::new(p).is_file()).collect()
}

// ---------- rename ----------
pub fn clean_newname(n: &str, strict: bool) -> R<String> {
    let mut n = if strict { n.split_whitespace().collect::<Vec<_>>().join(" ") } else { n.trim().to_string() };
    if n.is_empty() {
        return Err(tr("Enter the new file name.").into());
    }
    if !n.to_lowercase().ends_with(".kdbx") {
        n.push_str(".kdbx");
    }
    if n.to_lowercase() == ".kdbx" {
        return Err(tr("Enter the new file name.").into());
    }
    if n.chars().any(|c| c == '/' || (c as u32) < 0x20) {
        return Err(tr("The name cannot contain / or control characters.").into());
    }
    if strict && n.chars().any(|c| "<>:\"|?*\\".contains(c)) {
        return Err(tr("The name cannot contain \\ : * ? \" < > | because they cause problems on Windows and OneDrive.").into());
    }
    if n.starts_with('.') {
        return Err(tr("The name cannot start with a dot.").into());
    }
    if strict && n[..n.len() - 5].ends_with([' ', '.']) {
        return Err(tr("The name cannot end with a space or a dot before .kdbx.").into());
    }
    if n.len() > 240 {
        return Err(tr("The name is too long.").into());
    }
    Ok(n)
}

pub enum RenameOutcome {
    NeedsClose,
    Done { dst: String, warn: String },
}

/// The vault lock is taken only for the checks and to move the password: the rename
/// (which may go through the Finder and take seconds) happens without the lock.
pub fn do_rename(src: &str, newbase: &str, strict: bool, force: bool, vault: &Mutex<Vault>) -> R<RenameOutcome> {
    if Vault::exists() && !vault.lock().unwrap().is_unlocked() {
        // with the vault locked we cannot know whether the file has a saved password: renaming it would orphan it
        return Err(tr("Unlock the vault before renaming: the saved password must follow the file.").into());
    }
    if !Path::new(src).is_file() {
        return Err(tr("The file no longer exists. Press Refresh.").into());
    }
    let nb = clean_newname(newbase, strict)?;
    let dst = Path::new(src).with_file_name(&nb).to_string_lossy().into_owned();
    if dst == src {
        return Err(tr("The name is the same as the current one.").into());
    }
    if Path::new(&dst).exists() {
        let same = std::fs::canonicalize(src).ok() == std::fs::canonicalize(&dst).ok();
        if !same {
            return Err(tf!("The folder already contains a file called {}.", nb));
        }
    }
    if !force && kpx_running() {
        return Ok(RenameOutcome::NeedsClose);
    }
    if let Err(e) = std::fs::rename(src, &dst) {
        let (ok, _, err) = run(
            "osascript",
            &["-e", "on run argv\nset f to (POSIX file (item 1 of argv)) as alias\ntell application \"Finder\" to set name of f to (item 2 of argv)\nend run", src, &nb],
            None,
        );
        if !ok || !Path::new(&dst).is_file() {
            return Err(tf!("Cannot rename the file ({}).", err.lines().last().unwrap_or(&e.to_string())));
        }
    }
    let mut warn = String::new();
    if Vault::exists() {
        let v = vault.lock().unwrap();
        if !v.is_unlocked() {
            // locked for inactivity during the rename
            warn = tr(" The vault locked during the rename: if the database had a saved password, enter it again.").into();
        }
    }
    if warn.is_empty() && Vault::exists() {
        // outside the lock: re-reads and re-saves the KDBX
        if let Err(e) = crate::vault::rename(vault, src, &dst) {
            warn = tf!(" Could not move the password in the vault ({}): enter it again.", e);
        }
    }
    move_path_everywhere(src, &dst);
    config::log(&format!("renamed {} -> {}", basename(src), nb));
    Ok(RenameOutcome::Done { dst, warn })
}

pub fn set_alias(path: &str, alias: &str) {
    let a: String = alias.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(60).collect();
    let mut d: Dict<String> = load_dict(NAMES);
    if a.is_empty() {
        d.remove(path);
    } else {
        d.insert(path.to_string(), a);
    }
    save_dict(NAMES, &d);
}

// ---------- trash ----------
pub fn trash_file(p: &str) -> R<TrashRec> {
    let name = basename(p);
    let (ok, out, err) = run(
        "osascript",
        &["-e", "on run argv\nset f to (POSIX file (item 1 of argv)) as alias\ntell application \"Finder\" to set t to delete f\nreturn POSIX path of (t as alias)\nend run", p],
        None,
    );
    let mut dest = if ok { out.trim().to_string() } else { String::new() };
    if dest.is_empty() || Path::new(p).exists() {
        let stem = name.strip_suffix(".kdbx").unwrap_or(&name);
        dest = format!("{}/.Trash/{} (removed {} {}).kdbx", home().display(), stem, chrono::Local::now().format("%Y%m%d-%H%M%S"), &new_token()[..4]);
        if std::fs::rename(p, &dest).is_err() {
            std::fs::copy(p, &dest).and_then(|_| std::fs::remove_file(p)).map_err(|e| {
                tf!("{}: cannot move it to the Trash ({})", name, err.lines().last().map(String::from).unwrap_or_else(|| e.to_string()))
            })?;
        }
    }
    let rec = TrashRec { tid: new_token(), name, original: p.into(), pretty: pretty_dir(&dirname(p)), trashed: dest, when: now() };
    let mut d = load_trash();
    d.push(rec.clone());
    save_trash(&d);
    Ok(rec)
}

pub fn trash_view() -> Vec<TrashRec> {
    let d = load_trash();
    let live: Vec<TrashRec> = d.iter().filter(|t| !matches!(std::fs::metadata(&t.trashed), Err(e) if e.kind() == std::io::ErrorKind::NotFound)).cloned().collect();
    if live.len() != d.len() {
        save_trash(&live);
    }
    let mut live = live;
    live.sort_by_key(|t| std::cmp::Reverse(t.when));
    live
}

pub fn restore(tids: &[String]) -> (usize, Vec<String>) {
    let d = load_trash();
    let (mut done, mut errors, mut keep) = (0, Vec::new(), Vec::new());
    for t in d {
        if !tids.contains(&t.tid) {
            keep.push(t);
            continue;
        }
        if Path::new(&t.original).exists() {
            errors.push(tf!("{}: the original folder already contains a file with the same name", t.name));
            keep.push(t);
            continue;
        }
        let _ = std::fs::create_dir_all(dirname(&t.original));
        if std::fs::rename(&t.trashed, &t.original).is_err() {
            if let Err(e) = std::fs::copy(&t.trashed, &t.original).and_then(|_| std::fs::remove_file(&t.trashed)) {
                errors.push(tf!("{}: cannot restore it ({}). Use Put Back in the Finder Trash", t.name, e));
                keep.push(t);
                continue;
            }
        }
        done += 1;
    }
    save_trash(&keep);
    (done, errors)
}

// ---------- exclusions ----------
pub fn set_excluded(paths: &[String], on: bool) -> usize {
    let mut d: Dict<i64> = load_dict(EXCL_F);
    let mut n = 0;
    for p in paths {
        if on && !d.contains_key(p) {
            d.insert(p.clone(), now());
            n += 1;
        } else if !on && d.remove(p).is_some() {
            n += 1;
        }
    }
    save_dict(EXCL_F, &d);
    n
}
pub fn set_dir_excluded(dir: &str, on: bool) {
    let mut d: Dict<i64> = load_dict(EXCL_D);
    if on {
        d.entry(dir.to_string()).or_insert_with(now);
    } else {
        d.remove(dir);
    }
    save_dict(EXCL_D, &d);
}

// ---------- refresh: cleanup ----------
pub struct HealResult {
    pub removed: usize,
    pub orphans: Vec<String>, // paths in the vault that no longer exist
}
/// `vault_paths`: paths with a password in the vault, copied beforehand (no lock during the scan).
pub fn heal(vault_paths: &[String]) -> HealResult {
    let trashed: std::collections::HashSet<String> = load_trash().into_iter().map(|t| t.original).collect();
    let gone = |x: &str| x.starts_with('/') && !Path::new(x).exists() && root_available(x) && !trashed.contains(x);
    let mut removed = std::collections::BTreeSet::new();
    for f in [LIST, EXTRA, LASTSEL] {
        let ls = read_lines(f);
        let mut seen = std::collections::HashSet::new();
        let keep: Vec<String> = ls
            .iter()
            .filter(|l| {
                if gone(l) {
                    removed.insert((*l).clone());
                    false
                } else {
                    seen.insert((*l).clone())
                }
            })
            .cloned()
            .collect();
        if keep != ls {
            write_lines(f, &keep);
        }
    }
    for f in [RECENT, EXCL_F, EXCL_D] {
        let d: Dict<i64> = load_dict(f);
        let keep: Dict<i64> = d.iter().filter(|(k, _)| !gone(k)).map(|(k, v)| (k.clone(), *v)).collect();
        if keep.len() != d.len() {
            removed.extend(d.keys().filter(|k| !keep.contains_key(*k)).cloned());
            save_dict(f, &keep);
        }
    }
    for f in [NAMES, crate::clients::ASSIGN] {
        let d: Dict<String> = load_dict(f);
        let keep: Dict<String> = d.iter().filter(|(k, _)| !gone(k)).map(|(k, v)| (k.clone(), v.clone())).collect();
        if keep.len() != d.len() {
            removed.extend(d.keys().filter(|k| !keep.contains_key(*k)).cloned());
            save_dict(f, &keep);
        }
    }
    let orphans: Vec<String> = vault_paths.iter().filter(|p| gone(p)).cloned().collect();
    config::log(&format!("refresh: {} references removed, {} orphan passwords", removed.len(), orphans.len()));
    HealResult { removed: removed.len(), orphans }
}

// ---------- export ----------
pub const EXP_COLS: [&str; 7] = ["Name", "File", "Full path", "Password", "Saved password", "Shared", "Last modified"];

pub fn export_rows(paths: &[String], vault: &Vault, include_empty: bool) -> (Vec<Vec<String>>, usize) {
    let names: Dict<String> = load_dict(NAMES);
    let (mut out, mut k) = (Vec::new(), 0);
    for p in paths {
        let pw = vault.get(p).unwrap_or_default();
        if pw.is_empty() && !include_empty {
            continue;
        }
        if !pw.is_empty() {
            k += 1;
        }
        let mt = std::fs::metadata(p)
            .and_then(|m| m.modified())
            .map(|t| chrono::DateTime::<chrono::Local>::from(t).format("%d/%m/%Y %H:%M").to_string())
            .unwrap_or_default();
        let base = basename(p);
        let al = names.get(p).cloned().unwrap_or_default();
        out.push(vec![
            if al.is_empty() { short_name(&base) } else { al },
            base,
            p.clone(),
            pw.clone(),
            if pw.is_empty() { "No" } else { tr("Yes") }.into(),
            if is_shared(p) { tr("Yes") } else { "No" }.into(),
            mt,
        ]);
    }
    out.sort_by_key(|r| (r[0].to_lowercase(), r[2].to_lowercase()));
    (out, k)
}

pub fn write_export(dest: &str, rows: &[Vec<String>], xlsx: bool) -> R<()> {
    if xlsx {
        use rust_xlsxwriter::{Format, Workbook};
        let mut wb = Workbook::new();
        let ws = wb.add_worksheet();
        ws.set_name(tr("KeePass databases")).map_err(|e| e.to_string())?;
        let b = Format::new().set_bold();
        for (c, h) in EXP_COLS.iter().enumerate() {
            ws.write_string_with_format(0, c as u16, tr(*h), &b).map_err(|e| e.to_string())?;
        }
        for (r, row) in rows.iter().enumerate() {
            for (c, v) in row.iter().enumerate() {
                ws.write_string((r + 1) as u32, c as u16, v).map_err(|e| e.to_string())?;
            }
        }
        for (c, w) in [30.0, 34.0, 90.0, 28.0, 16.0, 12.0, 18.0].iter().enumerate() {
            ws.set_column_width(c as u16, *w).map_err(|e| e.to_string())?;
        }
        ws.set_freeze_panes(1, 0).map_err(|e| e.to_string())?;
        ws.autofilter(0, 0, rows.len() as u32, 6).map_err(|e| e.to_string())?;
        let buf = wb.save_to_buffer().map_err(|e| e.to_string())?;
        config::write_private(Path::new(dest), &buf).map_err(|e| tf!("Cannot save the file ({}).", e))
    } else {
        let q = |s: &str| format!("\"{}\"", s.replace('"', "\"\""));
        let mut s = String::from("\u{feff}");
        s.push_str(&EXP_COLS.iter().map(|c| q(tr(*c))).collect::<Vec<_>>().join(";"));
        s.push_str("\r\n");
        for r in rows {
            s.push_str(&r.iter().map(|c| q(c)).collect::<Vec<_>>().join(";"));
            s.push_str("\r\n");
        }
        config::write_private(Path::new(dest), s.as_bytes()).map_err(|e| tf!("Cannot save the file ({}).", e))
    }
}

pub fn in_cloud(p: &str) -> bool {
    p.contains("/Library/CloudStorage/") || p.contains("/Library/Mobile Documents/")
}

// ---------- migration from the Keychain (Python version) ----------
fn kc_acct(p: &str) -> String {
    if p.contains('"') || p.contains('\\') {
        use sha2::{Digest, Sha256};
        format!("sha:{}", Sha256::digest(p.as_bytes()).iter().map(|b| format!("{:02x}", b)).collect::<String>())
    } else {
        p.to_string()
    }
}
/// Reads the password from the old version's Keychain. Only once, on explicit request.
pub fn keychain_get(p: &str) -> Option<String> {
    use base64::Engine;
    let (ok, out, _) = run("security", &["find-generic-password", "-s", "KeePassXC Launcher", "-a", &kc_acct(p), "-w"], None);
    if !ok || out.trim().is_empty() {
        return None;
    }
    base64::engine::general_purpose::STANDARD.decode(out.trim()).ok().and_then(|b| String::from_utf8(b).ok())
}
pub fn keychain_delete(p: &str) -> bool {
    run("security", &["delete-generic-password", "-s", "KeePassXC Launcher", "-a", &kc_acct(p)], None).0
}

#[cfg(test)]
mod e2e {
    /// Opens in KeePassXC two test databases with different passwords read from the "vault".
    /// Usage: KPXL_E2E_DIR=<folder with one.kdbx/two.kdbx> cargo test -- --ignored open_in_keepassxc
    #[test]
    #[ignore]
    fn open_in_keepassxc() {
        let d = std::env::var("KPXL_E2E_DIR").unwrap();
        let (a, b) = (format!("{d}/one.kdbx"), format!("{d}/two.kdbx"));
        let saved: std::collections::HashMap<String, String> = [(a.clone(), "pw-one-1".to_string()), (b.clone(), "pw-two-2".to_string())].into();
        let r = super::open_dbs(&[a, b], &Default::default(), &saved, false, false, &[]).unwrap();
        match r {
            super::OpenOutcome::Done(m) => println!("RESULT: {m}"),
            super::OpenOutcome::NeedsRestart => println!("RESULT: restart needed"),
            super::OpenOutcome::Stale(s) => println!("RESULT: stale {s:?}"),
        }
    }
}
