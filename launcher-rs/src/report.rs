//! Per-wallet Excel report (no passwords): databases, status and entry health.
use crate::i18n::tr;
use crate::config::Dict;
use crate::index::{self, Index};
use crate::scan::Row;
use rust_xlsxwriter::{Format, Workbook};
use std::collections::{BTreeMap, HashMap, HashSet};

#[derive(Default, Clone, Copy)]
struct Stat {
    entries: usize,
    reused: usize,
    weak: usize,
    expired: usize,
}

pub fn write(dest: &str, rows: &[Row], assign: &Dict<String>, ix: Option<&Index>) -> Result<usize, String> {
    // per-database statistics from the index (if the vault is unlocked)
    let mut per_db: HashMap<String, Stat> = HashMap::new();
    if let Some(ix) = ix {
        let h = index::health(ix);
        let reused: HashSet<usize> = h.reused.iter().flatten().copied().collect();
        let weak: HashSet<usize> = h.weak.iter().copied().collect();
        let expired: HashSet<usize> = h.expired.iter().copied().collect();
        for (i, it) in ix.items.iter().enumerate() {
            let s = per_db.entry(it.db.clone()).or_default();
            s.entries += 1;
            s.reused += reused.contains(&i) as usize;
            s.weak += weak.contains(&i) as usize;
            s.expired += expired.contains(&i) as usize;
        }
    }
    let err = |e: rust_xlsxwriter::XlsxError| e.to_string();
    let mut wb = Workbook::new();
    let bold = Format::new().set_bold();
    let num = |s: Option<&Stat>, f: fn(&Stat) -> usize| s.map(|x| f(x).to_string()).unwrap_or_else(|| "—".into());

    let mut list: Vec<&Row> = rows.iter().filter(|r| !r.excluded()).collect();
    let client = |r: &Row| assign.get(&r.path).cloned().unwrap_or_else(|| tr("(no wallet)").into());
    list.sort_by_key(|r| (client(r).to_lowercase(), r.display().to_lowercase()));

    // sheet 1: summary per wallet
    let ws = wb.add_worksheet();
    ws.set_name(tr("Summary")).map_err(err)?;
    let head = ["Wallet", "Databases", tr("With password in vault"), tr("Entries"), tr("Reused passwords"), tr("Weak passwords"), tr("Expired entries")];
    for (c, h) in head.iter().enumerate() {
        ws.write_string_with_format(0, c as u16, *h, &bold).map_err(err)?;
    }
    let mut agg: BTreeMap<String, (usize, usize, Stat)> = BTreeMap::new();
    for r in &list {
        let a = agg.entry(client(r)).or_default();
        a.0 += 1;
        a.1 += r.pw as usize;
        if let Some(s) = per_db.get(&r.path) {
            a.2.entries += s.entries;
            a.2.reused += s.reused;
            a.2.weak += s.weak;
            a.2.expired += s.expired;
        }
    }
    for (i, (cl, (n, pw, s))) in agg.iter().enumerate() {
        let r = (i + 1) as u32;
        ws.write_string(r, 0, cl.replace('/', " › ")).map_err(err)?;
        ws.write_number(r, 1, *n as f64).map_err(err)?;
        ws.write_number(r, 2, *pw as f64).map_err(err)?;
        for (c, v) in [s.entries, s.reused, s.weak, s.expired].iter().enumerate() {
            ws.write_number(r, (c + 3) as u16, *v as f64).map_err(err)?;
        }
    }
    for (c, w) in [34.0, 10.0, 22.0, 8.0, 22.0, 16.0, 14.0].iter().enumerate() {
        ws.set_column_width(c as u16, *w).map_err(err)?;
    }
    ws.set_freeze_panes(1, 0).map_err(err)?;

    // sheet 2: detail per database
    let ws = wb.add_worksheet();
    ws.set_name("Databases").map_err(err)?;
    let head = [
        "Wallet", tr("Name"), "File", tr("Folder"), tr("Location"), tr("Modified"), tr("Size KB"), tr("Password in vault"), tr("Entries"), tr("Reused"), tr("Weak"), tr("Expired"),
        tr("To review"), tr("Full path"),
    ];
    for (c, h) in head.iter().enumerate() {
        ws.write_string_with_format(0, c as u16, *h, &bold).map_err(err)?;
    }
    for (i, r) in list.iter().enumerate() {
        let row = (i + 1) as u32;
        let s = per_db.get(&r.path);
        let mt = chrono::DateTime::from_timestamp(r.mtime, 0).map(|d| d.with_timezone(&chrono::Local).format("%d/%m/%Y %H:%M").to_string()).unwrap_or_default();
        let vals = [
            client(r).replace('/', " › "),
            r.display().to_string(),
            r.name.clone(),
            r.pretty.clone(),
            r.loc.clone(),
            mt,
            format!("{:.0}", r.size as f64 / 1024.0),
            if r.pw { tr("Yes") } else { "No" }.into(),
            num(s, |x| x.entries),
            num(s, |x| x.reused),
            num(s, |x| x.weak),
            num(s, |x| x.expired),
            r.flags.iter().map(|f| f.label()).collect::<Vec<_>>().join(", "),
            r.path.clone(),
        ];
        for (c, v) in vals.iter().enumerate() {
            ws.write_string(row, c as u16, v).map_err(err)?;
        }
    }
    for (c, w) in [28.0, 26.0, 30.0, 50.0, 12.0, 17.0, 13.0, 18.0, 7.0, 12.0, 8.0, 8.0, 24.0, 90.0].iter().enumerate() {
        ws.set_column_width(c as u16, *w).map_err(err)?;
    }
    ws.set_freeze_panes(1, 0).map_err(err)?;
    ws.autofilter(0, 0, list.len() as u32, (head.len() - 1) as u16).map_err(err)?;

    let buf = wb.save_to_buffer().map_err(err)?;
    crate::config::write_private(std::path::Path::new(dest), &buf).map_err(|e| tf!("Cannot save the report ({}).", e))?;
    Ok(list.len())
}
