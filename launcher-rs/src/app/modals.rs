//! Modal windows.
use super::*;

impl App {
    // ---------- modal windows ----------
    pub(super) fn modals(&mut self, ctx: &egui::Context) {
        let mut modal = std::mem::replace(&mut self.modal, Modal::None);
        let mut keep = true;
        let focus = std::mem::take(&mut self.focus_pending);
        let p = theme::pal(ctx);
        let pwfield = |ui: &mut egui::Ui, s: &mut String, hint: &str, focus: bool| -> bool {
            let r = ui.add(egui::TextEdit::singleline(s).password(true).hint_text(hint).desired_width(f32::INFINITY).margin(Margin::symmetric(10, 7)));
            if focus {
                r.request_focus();
            }
            r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter))
        };
        match &mut modal {
            Modal::None => {}
            Modal::Create { p1, p2, err } => {
                let busy = self.busy;
                theme::modal(ctx, "Create the password vault", |ui| {
                    ui.label("The database passwords are saved in a KeePass database (vault.kdbx) on this Mac,\nprotected by a master password. No Keychain.\nIf you already had a vault from the previous version, use the same password: it will be imported.");
                    ui.label(RichText::new("If you forget it, there is no way to recover them.").strong());
                    let e1 = pwfield(ui, p1, "Master password (at least 8 characters)", focus);
                    let e2 = pwfield(ui, p2, "Repeat the master password", false);
                    if !err.is_empty() {
                        ui.colored_label(p.danger, err.as_str());
                    }
                    ui.horizontal(|ui| {
                        let go = ui.add_enabled(!busy, theme::primary(p, "Create vault")).clicked() || !busy && (e1 && !p2.is_empty() || e2);
                        if go {
                            if p1 != p2 {
                                *err = "The two passwords do not match.".into();
                            } else {
                                err.clear();
                                let m = p1.clone();
                                self.spawn_busy(ctx, move || Msg::VaultReady(Vault::create(&m)));
                            }
                        }
                        if ui.add_enabled(!busy, theme::btn("Continue without saved passwords")).clicked() {
                            self.skip_vault = true;
                            keep = false;
                            if let Some(paths) = self.after_unlock.take() {
                                self.pending_open = Some((paths, HashMap::new(), false, true, vec![]));
                            }
                        }
                        if busy {
                            ui.spinner();
                        }
                    });
                });
            }
            Modal::Unlock { pw, err } => {
                let busy = self.busy;
                theme::modal(ctx, "Unlock the vault", |ui| {
                    let enter = pwfield(ui, pw, "Master password", focus);
                    if !err.is_empty() {
                        ui.colored_label(p.danger, err.as_str());
                    }
                    ui.horizontal(|ui| {
                        if (ui.add_enabled(!busy, theme::primary(p, "Unlock")).clicked() || enter && !busy) && !pw.is_empty() {
                            err.clear();
                            let m = pw.clone();
                            self.spawn_busy(ctx, move || Msg::VaultReady(Vault::open(&m)));
                        }
                        if ui.add_enabled(!busy, theme::btn("Continue without")).clicked() {
                            self.skip_vault = true;
                            keep = false;
                            if let Some(paths) = self.after_unlock.take() {
                                self.pending_open = Some((paths, HashMap::new(), false, true, vec![]));
                            }
                        }
                        if busy {
                            ui.spinner();
                        }
                    });
                });
            }
            Modal::Reauth { pw, err, .. } => {
                let busy = self.busy;
                theme::modal(ctx, "Confirm with the master password", |ui| {
                    ui.label("Needed to show, copy or export passwords (valid for 5 minutes).");
                    let enter = pwfield(ui, pw, "Master password", focus);
                    if !err.is_empty() {
                        ui.colored_label(p.danger, err.as_str());
                    }
                    ui.horizontal(|ui| {
                        if (ui.add_enabled(!busy, theme::primary(p, "Confirm")).clicked() || enter && !busy) && !pw.is_empty() {
                            err.clear();
                            let m = pw.clone();
                            self.spawn_busy(ctx, move || Msg::Reauth(Vault::check_master(&m)));
                        }
                        if ui.add_enabled(!busy, theme::btn("Cancel")).clicked() {
                            keep = false;
                        }
                        if busy {
                            ui.spinner();
                        }
                    });
                });
            }
            Modal::ChangeMaster { p1, p2, err } => {
                let busy = self.busy;
                theme::modal(ctx, "Change master password", |ui| {
                    pwfield(ui, p1, "New master password (at least 8 characters)", focus);
                    pwfield(ui, p2, "Repeat the new password", false);
                    if !err.is_empty() {
                        ui.colored_label(p.danger, err.as_str());
                    }
                    ui.horizontal(|ui| {
                        if ui.add_enabled(!busy, theme::primary(p, "Change")).clicked() {
                            if p1 != p2 {
                                *err = "The two passwords do not match.".into();
                            } else {
                                err.clear();
                                let (m, v) = (p1.clone(), self.vault.clone());
                                // Argon2id outside the lock; the lock is only needed to rewrite the file
                                self.spawn_busy(ctx, move || Msg::MasterChanged(vault::change_master(&v, &m)));
                            }
                        }
                        if ui.add_enabled(!busy, theme::btn("Cancel")).clicked() {
                            keep = false;
                        }
                        if busy {
                            ui.spinner();
                        }
                    });
                });
            }
            Modal::SetPw { paths, pw, verify } => {
                let n = paths.len();
                theme::modal(ctx, "Database password", |ui| {
                    ui.label(if n == 1 { basename(&paths[0]) } else { format!("{n} databases with the same password") });
                    let enter = pwfield(ui, pw, "KeePass password", focus);
                    ui.checkbox(verify, "Check that it opens the database before saving it");
                    ui.horizontal(|ui| {
                        if (ui.add(theme::primary(p, "Save to the vault")).clicked() || enter) && !pw.is_empty() {
                            let (paths, pw2, verify, tx, v, c) = (paths.clone(), pw.clone(), *verify, self.tx.clone(), self.vault.clone(), ctx.clone());
                            std::thread::spawn(move || {
                                let ok: Vec<(String, Result<bool, String>)> = if verify {
                                    kdb::verify_many(paths.iter().map(|p| (p.clone(), pw2.clone())).collect())
                                } else {
                                    paths.iter().map(|p| (p.clone(), Ok(true))).collect()
                                };
                                let (mut good, mut failed, mut errors) = (vec![], vec![], vec![]);
                                for (p, r) in ok {
                                    match r {
                                        Ok(true) => good.push((p, pw2.clone())),
                                        Ok(false) => failed.push(basename(&p)),
                                        Err(_) => errors.push(basename(&p)),
                                    }
                                }
                                let mut saved = good.len();
                                if let Err(e) = vault::set_many(&v, &good) {
                                    errors.push(e);
                                    saved = 0;
                                }
                                let _ = tx.send(Msg::PwSaved { saved, failed, errors, unverified: !verify });
                                c.request_repaint();
                            });
                            keep = false;
                        }
                        if ui.add(theme::btn("Cancel")).clicked() {
                            keep = false;
                        }
                    });
                });
            }
            Modal::ShowPw { name, pw, until } => {
                let left = until.saturating_duration_since(Instant::now()).as_secs();
                theme::modal(ctx, "Saved password", |ui| {
                    ui.label(name.as_str());
                    ui.add(egui::TextEdit::singleline(pw).desired_width(320.0).font(egui::TextStyle::Monospace).interactive(false));
                    ui.label(format!("Closes in {left} s"));
                    ui.horizontal(|ui| {
                        if ui.add(theme::primary(p, "Copy")).clicked() {
                            ops::copy_clip(pw);
                            let p = pw.clone();
                            std::thread::spawn(move || {
                                std::thread::sleep(Duration::from_secs(30));
                                ops::clear_clip_if(&p);
                            });
                        }
                        if ui.add(theme::btn("Close")).clicked() {
                            keep = false;
                        }
                    });
                });
                if left == 0 {
                    keep = false;
                }
                ctx.request_repaint_after(Duration::from_millis(500));
                if !keep {
                    use zeroize::Zeroize;
                    pw.zeroize();
                }
            }
            Modal::Rename { path, text } => {
                theme::modal(ctx, "Rename the file", |ui| {
                    ui.label(format!("Now: {}", basename(path)));
                    let r = ui.add(egui::TextEdit::singleline(text).desired_width(360.0));
                    if focus {
                        r.request_focus();
                    }
                    let enter = r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
                    ui.label("The file is renamed on disk; password, short name and recents follow it.");
                    ui.horizontal(|ui| {
                        if ui.add(theme::primary(p, "Rename")).clicked() || enter {
                            let (p, t) = (path.clone(), text.clone());
                            keep = false;
                            self.pending_rename = Some((p, t, false));
                        }
                        if ui.add(theme::btn("Cancel")).clicked() {
                            keep = false;
                        }
                    });
                });
            }
            Modal::NeedsClose { path, text } => {
                theme::modal(ctx, "KeePassXC is running", |ui| {
                    ui.label("Renaming a file while KeePassXC has it open can cause problems.\nQuit KeePassXC, or rename anyway.");
                    ui.horizontal(|ui| {
                        if ui.add(theme::danger(p, "Rename anyway")).clicked() {
                            self.pending_rename = Some((path.clone(), text.clone(), true));
                            keep = false;
                        }
                        if ui.add(theme::btn("Cancel")).clicked() {
                            keep = false;
                        }
                    });
                });
            }
            Modal::Alias { path, text } => {
                theme::modal(ctx, "Short name", |ui| {
                    ui.label("Just a label: the file is not renamed. Empty = original name.");
                    let r = ui.add(egui::TextEdit::singleline(text).desired_width(320.0));
                    if focus {
                        r.request_focus();
                    }
                    let enter = r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
                    ui.horizontal(|ui| {
                        if ui.add(theme::primary(p, "Save")).clicked() || enter {
                            ops::set_alias(path, text);
                            keep = false;
                            self.refresh(ctx);
                        }
                        if ui.add(theme::btn("Cancel")).clicked() {
                            keep = false;
                        }
                    });
                });
            }
            Modal::ConfirmTrash(paths) => {
                theme::modal(ctx, "Move to Trash", |ui| {
                    ui.label(format!("Moving {} to the macOS Trash. You can restore them from the Trash tab.", plural(paths.len(), "database", "databases")));
                    for p in paths.iter().take(8) {
                        ui.label(format!("• {} ({})", basename(p), pretty_dir(&dirname(p))));
                    }
                    ui.horizontal(|ui| {
                        if ui.add(theme::danger(p, "Move to Trash")).clicked() {
                            let (mut ok, mut errs) = (0, vec![]);
                            for p in paths.iter() {
                                match ops::trash_file(p) {
                                    Ok(_) => ok += 1,
                                    Err(e) => errs.push(e),
                                }
                            }
                            let m = format!("Moved to the Trash: {}.", ok);
                            if errs.is_empty() { self.say(m) } else { self.fail(format!("{m} {}", errs.join(" "))) }
                            keep = false;
                            self.refresh(ctx);
                        }
                        if ui.add(theme::btn("Cancel")).clicked() {
                            keep = false;
                        }
                    });
                });
            }
            Modal::Restart { paths, given, skip } => {
                theme::modal(ctx, "KeePassXC is already running", |ui| {
                    ui.label("To unlock the databases with their saved passwords, KeePassXC must be restarted.\nIf it has unsaved changes it may not quit.");
                    ui.horizontal(|ui| {
                        if ui.add(theme::primary(p, "Restart and open")).clicked() {
                            self.pending_open = Some((paths.clone(), given.clone(), true, false, skip.clone()));
                            keep = false;
                        }
                        if ui.add(theme::btn("Open without unlocking")).clicked() {
                            self.pending_open = Some((paths.clone(), HashMap::new(), false, true, vec![]));
                            keep = false;
                        }
                        if ui.add(theme::btn("Cancel")).clicked() {
                            keep = false;
                        }
                    });
                });
            }
            Modal::Quick { q, sel } => {
                // results: databases (name, short name, wallet) and entries from the index
                let words: Vec<String> = q.split_whitespace().map(|w| w.to_lowercase()).collect();
                let mut res: Vec<(String, String, String)> = Vec::new(); // (label, detail, db to open)
                if !words.is_empty() {
                    for r in self.rows.iter().filter(|r| !r.excluded() && !is_old_file(r)) {
                        let c = self.client_label(&r.path);
                        let hay = format!("{} {} {} {}", r.name, r.alias, c, r.pretty).to_lowercase();
                        if words.iter().all(|w| hay.contains(w)) {
                            res.push((format!("🗄  {}", r.display()), if c.is_empty() { r.pretty.clone() } else { c }, r.path.clone()));
                        }
                        if res.len() >= 8 {
                            break;
                        }
                    }
                    if let Some(ix) = &self.index {
                        for i in index::search(ix, q, 8) {
                            let it = &ix.items[i];
                            res.push((format!("🔑  {}", if it.title.is_empty() { "(untitled)" } else { &it.title }), format!("{} · {}", it.user, basename(&it.db)), it.db.clone()));
                        }
                    }
                }
                if *sel >= res.len() {
                    *sel = res.len().saturating_sub(1);
                }
                let (up, down, enter, esc) = ctx.input(|i| (i.key_pressed(Key::ArrowUp), i.key_pressed(Key::ArrowDown), i.key_pressed(Key::Enter), i.key_pressed(Key::Escape)));
                if down && *sel + 1 < res.len() {
                    *sel += 1;
                }
                if up && *sel > 0 {
                    *sel -= 1;
                }
                theme::modal(ctx, "Quick open", |ui| {
                    ui.set_min_width(560.0);
                    let r = ui.add(egui::TextEdit::singleline(q).hint_text("Database, wallet or entry…").desired_width(f32::INFINITY).margin(Margin::symmetric(12, 9)));
                    if focus || !r.has_focus() {
                        r.request_focus();
                    }
                    if r.changed() {
                        *sel = 0;
                    }
                    ui.add_space(6.0);
                    if q.trim().is_empty() {
                        ui.label(RichText::new("Type to search. ↑↓ to choose, Enter to open, Esc to close.").color(p.muted).size(12.0));
                    } else if res.is_empty() {
                        ui.label(RichText::new(if self.index.is_none() { "No database found (unlock the vault to search the entries)." } else { "No results." }).color(p.muted));
                    }
                    for (i, (l, d, path)) in res.iter().enumerate() {
                        let selected = i == *sel;
                        let resp = ui.add(egui::Button::new(RichText::new(format!("{l}    {d}")).color(if selected { p.accent_text } else { p.text })).fill(if selected { p.accent_soft } else { egui::Color32::TRANSPARENT }).stroke(egui::Stroke::NONE).min_size(egui::vec2(ui.available_width(), 30.0)));
                        if resp.clicked() {
                            self.pending_open_one = Some(path.clone());
                            keep = false;
                        }
                    }
                });
                if enter && !res.is_empty() {
                    self.pending_open_one = Some(res[*sel].2.clone());
                    keep = false;
                }
                if esc {
                    keep = false;
                }
            }
            Modal::Rule { folder, node, err } => {
                let order = self.tree_order();
                theme::modal(ctx, "Automatic rule", |ui| {
                    ui.label(RichText::new("The files in this folder (and subfolders) go to the chosen wallet.").color(p.muted));
                    ui.horizontal(|ui| {
                        ui.label("Folder:");
                        ui.label(RichText::new(if folder.is_empty() { "none".to_string() } else { pretty_dir(folder) }).strong());
                        if ui.add(theme::btn("📁  Choose…")).clicked() {
                            let mut d = rfd::FileDialog::new().set_title("Wallet database folder");
                            if !folder.is_empty() {
                                d = d.set_directory(&*folder);
                            }
                            if let Some(f) = d.pick_folder() {
                                *folder = f.to_string_lossy().into_owned();
                            }
                        }
                    });
                    ui.horizontal(|ui| {
                        ui.label("Wallet:");
                        egui::ComboBox::from_id_salt("rule_node").selected_text(node.replace('/', " › ")).width(300.0).show_ui(ui, |ui| {
                            for n in &order {
                                ui.selectable_value(node, n.clone(), format!("{}{}", "    ".repeat(clients::depth(n)), clients::leaf(n)));
                            }
                        });
                    });
                    if !folder.is_empty() {
                        let n = self.rows.iter().filter(|r| r.path.starts_with(&format!("{}/", folder.trim_end_matches('/')))).count();
                        ui.label(RichText::new(format!("{} in the folder.", plural(n, "database", "databases"))).color(p.muted).size(12.0));
                    }
                    if !err.is_empty() {
                        ui.colored_label(p.danger, err.as_str());
                    }
                    ui.horizontal(|ui| {
                        if ui.add(theme::primary(p, "Save and apply")).clicked() {
                            if folder.is_empty() || !self.nodes.contains(node) {
                                *err = "Choose a folder and a wallet.".into();
                            } else {
                                let f = folder.trim_end_matches('/').to_string();
                                self.rules.retain(|r| r.folder.trim_end_matches('/') != f);
                                self.rules.push(clients::Rule { folder: f, node: node.clone() });
                                clients::save_rules(&self.rules);
                                self.pending_rules = true;
                                keep = false;
                            }
                        }
                        if ui.add(theme::btn("Cancel")).clicked() {
                            keep = false;
                        }
                    });
                });
            }
            Modal::ClientName { mode, name, err } => {
                let title = match mode {
                    ClientNameMode::New { parent: None, .. } => "New wallet".to_string(),
                    ClientNameMode::New { parent: Some(par), .. } => format!("New subfolder in {}", par.replace('/', " › ")),
                    ClientNameMode::Rename(n) => format!("Rename \"{}\"", clients::leaf(n)),
                };
                theme::modal(ctx, &title, |ui| {
                    let r = ui.add(egui::TextEdit::singleline(name).hint_text("Name").desired_width(f32::INFINITY).margin(Margin::symmetric(10, 7)));
                    if focus {
                        r.request_focus();
                    }
                    let enter = r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
                    if let ClientNameMode::New { assign, .. } = mode {
                        if !assign.is_empty() {
                            ui.label(RichText::new(format!("{} will be assigned to it.", plural(assign.len(), "database", "databases"))).color(p.muted));
                        }
                    }
                    if !err.is_empty() {
                        ui.colored_label(p.danger, err.as_str());
                    }
                    ui.horizontal(|ui| {
                        if ui.add(theme::primary(p, "Save")).clicked() || enter {
                            match mode {
                                ClientNameMode::New { parent, assign } => match clients::add(parent.as_deref(), name) {
                                    Ok(full) => {
                                        if let Some(par) = parent {
                                            let mut cur = Some(par.as_str());
                                            while let Some(x) = cur {
                                                self.expanded.insert(x.to_string());
                                                cur = parent_of(x);
                                            }
                                            save_expanded(&self.expanded);
                                        }
                                        if !assign.is_empty() {
                                            clients::assign(assign, Some(&full));
                                            self.pending_place = Some(assign.clone());
                                        }
                                        backup::touch();
                                        self.say(format!("Created {}.", full.replace('/', " › ")));
                                        keep = false;
                                    }
                                    Err(e) => *err = e,
                                },
                                ClientNameMode::Rename(old) => match clients::rename(old, name) {
                                    Ok(new) => {
                                        if let Some(ClientFilter::Node(x)) = &self.client_filter {
                                            if clients::within(x, old) {
                                                self.client_filter = Some(ClientFilter::Node(format!("{new}{}", &x[old.len()..])));
                                            }
                                        }
                                        self.assign = clients::assignments();
                                        let moved: Vec<String> = self.expanded.iter().filter(|x| clients::within(x, old)).cloned().collect();
                                        for x in moved {
                                            self.expanded.remove(&x);
                                            self.expanded.insert(format!("{new}{}", &x[old.len()..]));
                                        }
                                        save_expanded(&self.expanded);
                                        self.pending_place = Some(self.assign.iter().filter(|(_, n)| clients::within(n, &new)).map(|(k, _)| k.clone()).collect());
                                        self.say(format!("Renamed to {}.", new.replace('/', " › ")));
                                        keep = false;
                                    }
                                    Err(e) => *err = e,
                                },
                            }
                            self.reload_clients();
                        }
                        if ui.add(theme::btn("Cancel")).clicked() {
                            keep = false;
                        }
                    });
                });
            }
            Modal::DeleteClient(n) => {
                let k = self.count_in(n);
                theme::modal(ctx, "Delete wallet", |ui| {
                    ui.label(format!("Deleting \"{}\" with its subfolders.", n.replace('/', " › ")));
                    ui.label(RichText::new(format!("The {} assigned stay where they are on disk and in the vault, but without a wallet.", plural(k, "database", "databases"))).color(p.muted));
                    ui.horizontal(|ui| {
                        if ui.add(theme::danger(p, "Delete")).clicked() {
                            let freed = clients::remove(n);
                            self.reload_clients();
                            self.pending_place = Some(freed);
                            self.say(format!("Wallet deleted: {}.", n.replace('/', " › ")));
                            keep = false;
                        }
                        if ui.add(theme::btn("Cancel")).clicked() {
                            keep = false;
                        }
                    });
                });
            }
            Modal::RestoreBackup(b) => {
                let mut db_dest: Option<backup::DbDest> = None;
                theme::modal(ctx, "Restore backup", |ui| {
                    ui.set_max_width(560.0);
                    ui.label(format!("Backup of {} ({}). What do you want to restore?", fmt_time(b.created), b.reason));
                    ui.add_space(6.0);
                    ui.label(RichText::new("Launcher vault").strong());
                    ui.label(RichText::new("Vault, wallets, names and exclusions go back to how they were. First I save the current state in a new backup. After the restore, unlock the vault with the master password of that time.").color(p.muted).size(12.5));
                    if ui.add_enabled(b.has_vault, theme::danger(p, "Restore the vault")).clicked() {
                        self.vault.lock().unwrap().lock();
                        self.say("Restoring…");
                        let (tx, c, path) = (self.tx.clone(), ctx.clone(), b.path.clone());
                        std::thread::spawn(move || {
                            // no vault change can save over the restore
                            let _w = vault::write_guard();
                            let _ = tx.send(Msg::Restored(backup::restore(&path)));
                            c.request_repaint();
                        });
                        keep = false;
                    }
                    ui.add_space(8.0);
                    ui.separator();
                    ui.label(RichText::new(format!("Other KeePass databases ({})", b.n_dbs)).strong());
                    if b.n_dbs == 0 {
                        ui.label(RichText::new("This backup does not contain database copies.").color(p.muted).size(12.5));
                    } else {
                        ui.label(RichText::new("\"At the original paths\" replaces the current files (KeePassXC closed); each one is first saved as ….before-restore-<date>.old.kdbx. \"Into a folder\" does not touch the originals.").color(p.muted).size(12.5));
                        ui.horizontal_wrapped(|ui| {
                            if ui.add(theme::danger(p, "At the original paths")).clicked() {
                                db_dest = Some(backup::DbDest::Originals);
                            }
                            if ui.add(theme::btn("Into a folder…")).clicked() {
                                if let Some(d) = rfd::FileDialog::new().set_title("Folder to extract the databases into").pick_folder() {
                                    db_dest = Some(backup::DbDest::Folder(d));
                                }
                            }
                        });
                    }
                    ui.add_space(8.0);
                    if ui.add(theme::btn("Cancel")).clicked() {
                        keep = false;
                    }
                });
                if let Some(d) = db_dest {
                    self.say("Restoring the databases…");
                    let (tx, c, path) = (self.tx.clone(), ctx.clone(), b.path.clone());
                    std::thread::spawn(move || {
                        let _ = tx.send(Msg::RestoredDb(backup::restore_databases(&path, &d)));
                        c.request_repaint();
                    });
                    keep = false;
                }
            }
            Modal::OpenPw { all, queue, given, to_save, pw, save, err } => {
                let busy = self.busy;
                let cur = queue[0].clone();
                let mut skip_now = false;
                theme::modal(ctx, "Database password", |ui| {
                    ui.label(RichText::new(basename(&cur)).strong().size(15.0));
                    ui.label(RichText::new(pretty_dir(&dirname(&cur))).color(p.muted));
                    if queue.len() > 1 {
                        ui.label(RichText::new(format!("After this one: {} more without a saved password.", queue.len() - 1)).color(p.muted).size(12.0));
                    }
                    ui.add_space(4.0);
                    let enter = pwfield(ui, pw, "KeePass password of the database", focus);
                    ui.checkbox(save, "Store the password in the vault (next time it opens by itself)");
                    if !err.is_empty() {
                        ui.colored_label(p.danger, err.as_str());
                    }
                    ui.add_space(4.0);
                    ui.horizontal(|ui| {
                        if (ui.add_enabled(!busy, theme::primary(p, "Next")).clicked() || enter && !busy) && !pw.is_empty() {
                            err.clear();
                            let (path, m) = (cur.clone(), pw.clone());
                            self.spawn_busy(ctx, move || {
                                let ok = kdb::verify(&path, &m);
                                Msg::OpenPwChecked { path, ok }
                            });
                        }
                        if ui.add_enabled(!busy, theme::btn("Skip")).on_hover_text("It is opened anyway: you enter the password in KeePassXC").clicked() {
                            skip_now = true;
                        }
                        if ui.add_enabled(!busy, theme::btn("Cancel")).clicked() {
                            keep = false;
                        }
                        if busy {
                            ui.spinner();
                        }
                    });
                });
                if skip_now {
                    queue.remove(0);
                    pw.clear();
                    err.clear();
                    self.focus_pending = true;
                    if queue.is_empty() {
                        keep = false;
                        self.pending_finish = Some((std::mem::take(all), std::mem::take(given), std::mem::take(to_save)));
                    }
                }
            }
            Modal::Stale { paths, stale, restart, given } => {
                theme::modal(ctx, "Saved password not valid", |ui| {
                    ui.label("For these databases the password in the vault no longer opens them:");
                    for p in stale.iter() {
                        ui.label(format!("• {}", basename(p)));
                    }
                    ui.horizontal(|ui| {
                        if ui.add(theme::primary(p, "Open without using those passwords")).clicked() {
                            self.pending_open = Some((paths.clone(), given.clone(), *restart, false, stale.clone()));
                            keep = false;
                        }
                        if ui.add(theme::btn("Fix passwords…")).clicked() {
                            self.pending_modal = Some(Modal::SetPw { paths: stale.clone(), pw: String::new(), verify: true });
                            keep = false;
                        }
                        if ui.add(theme::btn("Cancel")).clicked() {
                            keep = false;
                        }
                    });
                });
            }
            Modal::ExportOpts { xlsx, include_empty } => {
                theme::modal(ctx, "Export the list with the passwords", |ui| {
                    ui.label("The file will contain the passwords in clear text: keep it safe.");
                    ui.horizontal(|ui| {
                        ui.radio_value(xlsx, true, "Excel (.xlsx)");
                        ui.radio_value(xlsx, false, "CSV (;)");
                    });
                    ui.checkbox(include_empty, "Include the databases without a saved password too");
                    ui.horizontal(|ui| {
                        if ui.add(theme::primary(p, "Continue")).clicked() {
                            self.pending_auth = Some(Then::Export(*xlsx, *include_empty));
                            keep = false;
                        }
                        if ui.add(theme::btn("Cancel")).clicked() {
                            keep = false;
                        }
                    });
                });
            }
            Modal::CloudExport { dest, xlsx, include_empty } => {
                theme::modal(ctx, "The file will end up in the cloud", |ui| {
                    ui.label(format!("{} would be synced with the passwords in clear text.", basename(dest)));
                    ui.label(pretty_dir(&dirname(dest)));
                    ui.horizontal(|ui| {
                        if ui.add(theme::danger(p, "Save anyway")).clicked() {
                            let paths = if self.sel.is_empty() { self.rows.iter().filter(|r| !r.excluded()).map(|r| r.path.clone()).collect() } else { self.selected_paths() };
                            let (d, x, i) = (dest.clone(), *xlsx, *include_empty);
                            keep = false;
                            self.finish_export(&d, x, i, paths);
                        }
                        if ui.add(theme::btn("Cancel")).clicked() {
                            keep = false;
                        }
                    });
                });
            }
            Modal::ComparePw { paths, pw, bad } => {
                theme::modal(ctx, "Passwords for the comparison", |ui| {
                    ui.label("One or both databases have no saved password (or it does not work).");
                    for i in 0..2 {
                        ui.label(basename(&paths[i]) + if bad[i] { "  — wrong password" } else { "" });
                        pwfield(ui, &mut pw[i], "Password (empty = the saved one)", focus && i == 0);
                    }
                    ui.horizontal(|ui| {
                        if ui.add(theme::primary(p, "Compare")).clicked() {
                            self.start_compare(ctx, paths.clone(), pw.clone());
                        }
                        if ui.add(theme::btn("Cancel")).clicked() {
                            keep = false;
                        }
                    });
                });
            }
            Modal::Compare { c, paths, pws } => {
                let mut open_merge: Option<(merge::Mode, usize)> = None;
                theme::modal(ctx, "Comparison", |ui| {
                    compare_ui(ui, p, c);
                    ui.add_space(10.0);
                    ui.separator();
                    ui.label(RichText::new("Merge").strong());
                    let (na, nb) = (c.missing_a.len(), c.missing_b.len());
                    ui.horizontal_wrapped(|ui| {
                        if ui
                            .add_enabled(nb > 0, theme::btn(format!("⇐  Copy to A the entries only in B ({nb})")))
                            .on_hover_text("Adds to A only the entries it does not have. Entries already in A are not touched.")
                            .clicked()
                        {
                            open_merge = Some((merge::Mode::Missing, 0));
                        }
                        if ui
                            .add_enabled(na > 0, theme::btn(format!("⇒  Copy to B the entries only in A ({na})")))
                            .on_hover_text("Adds to B only the entries it does not have. Entries already in B are not touched.")
                            .clicked()
                        {
                            open_merge = Some((merge::Mode::Missing, 1));
                        }
                    });
                    ui.horizontal_wrapped(|ui| {
                        let tip = "Full KeePassXC merge: adds the missing entries and updates the older ones with the more recent ones (the previous version stays in the history).";
                        if ui.add(theme::btn("Merge B into A…")).on_hover_text(tip).clicked() {
                            open_merge = Some((merge::Mode::Full, 0));
                        }
                        if ui.add(theme::btn("Merge A into B…")).on_hover_text(tip).clicked() {
                            open_merge = Some((merge::Mode::Full, 1));
                        }
                    });
                    ui.add_space(8.0);
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.add(theme::primary(p, "Close")).clicked() {
                            keep = false;
                        }
                    });
                });
                if let Some((mode, target)) = open_merge {
                    keep = false;
                    let source = 1 - target;
                    let changes = match mode {
                        merge::Mode::Missing => Some(if target == 0 { &c.only_b } else { &c.only_a }.iter().map(|l| l.label.clone()).collect()),
                        merge::Mode::Full => {
                            let (t, s, pt, ps) = (paths[target].clone(), paths[source].clone(), pws[target].clone(), pws[source].clone());
                            let (tx, cx) = (self.tx.clone(), ctx.clone());
                            std::thread::spawn(move || {
                                let _ = tx.send(Msg::MergePreview(merge::preview_full(&t, &s, &pt, &ps)));
                                cx.request_repaint();
                            });
                            None
                        }
                    };
                    self.pending_modal = Some(Modal::Merge {
                        mode,
                        target,
                        c: c.clone(),
                        paths: paths.clone(),
                        pws: pws.clone(),
                        changes,
                        running: false,
                        err: String::new(),
                    });
                }
            }
            Modal::Merge { mode, target, c, paths, pws, changes, running, err } => {
                let (t, s) = (*target, 1 - *target);
                let (tn, sn) = (basename(&paths[t]), basename(&paths[s]));
                let (tl, sl) = (if t == 0 { "A" } else { "B" }, if s == 0 { "A" } else { "B" });
                let title = match mode {
                    merge::Mode::Full => format!("Merge {sl} into {tl}"),
                    merge::Mode::Missing => format!("Copy to {tl} the entries only in {sl}"),
                };
                let mut back = false;
                theme::modal(ctx, &title, |ui| {
                    ui.set_max_width(640.0);
                    ui.horizontal(|ui| {
                        theme::pill(ui, format!("target {tl}"), p.accent);
                        ui.label(RichText::new(format!("{tn}  ·  {}", pretty_dir(&dirname(&paths[t])))).strong());
                    });
                    ui.horizontal(|ui| {
                        theme::pill(ui, format!("source {sl}"), p.muted);
                        ui.label(format!("{sn}  ·  {} (not modified)", pretty_dir(&dirname(&paths[s]))));
                    });
                    ui.add_space(4.0);
                    ui.label(
                        RichText::new(match mode {
                            merge::Mode::Full => "KeePassXC merge: adds the missing entries and updates the older ones with the more recent ones; the previous version stays in the entry history.",
                            merge::Mode::Missing => "Copies only the missing entries, with attachments and history. Entries already in the target are not touched.",
                        })
                        .color(p.muted),
                    );
                    ui.label(RichText::new("Before writing I save a copy of the target in the same folder (….before-merge-<date>.old.kdbx). If anything goes wrong I put it back.").color(p.muted).size(12.0));
                    ui.add_space(6.0);
                    match changes {
                        None => {
                            ui.horizontal(|ui| {
                                ui.spinner();
                                ui.label("Computing the changes (KeePassXC preview)…");
                            });
                        }
                        Some(v) if v.is_empty() && err.is_empty() => {
                            theme::banner(ui, p.ok, "✔", "No change to make: the target already has everything.");
                        }
                        Some(v) => {
                            if !v.is_empty() {
                                ui.label(RichText::new(format!("Changes that will be applied ({}):", v.len())).strong());
                                egui::ScrollArea::vertical().max_height(220.0).auto_shrink([false, true]).show(ui, |ui| {
                                    for l in v.iter() {
                                        ui.label(RichText::new(l).size(12.5));
                                    }
                                });
                            }
                        }
                    }
                    if !err.is_empty() {
                        ui.colored_label(p.danger, err.as_str());
                        if err.contains("Quit KeePassXC") && ui.add(theme::btn("Quit KeePassXC")).clicked() {
                            let (tx, cx) = (self.tx.clone(), ctx.clone());
                            std::thread::spawn(move || {
                                let _ = tx.send(Msg::KpxClosed(ops::quit_kpx()));
                                cx.request_repaint();
                            });
                        }
                    }
                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        let ready = changes.as_ref().is_some_and(|v| !v.is_empty()) && !*running;
                        let label = if *running { "Merging…" } else { "Merge" };
                        if ui.add_enabled(ready, theme::primary(p, label)).clicked() {
                            *running = true;
                            err.clear();
                            let uuids = if t == 0 { c.missing_b.clone() } else { c.missing_a.clone() };
                            let (m, tp, sp, pt, ps) = (*mode, paths[t].clone(), paths[s].clone(), pws[t].clone(), pws[s].clone());
                            let (tx, cx) = (self.tx.clone(), ctx.clone());
                            std::thread::spawn(move || {
                                let _ = tx.send(Msg::Merged(merge::apply(m, &tp, &sp, &pt, &ps, &uuids)));
                                cx.request_repaint();
                            });
                        }
                        if *running {
                            ui.spinner();
                        }
                        if ui.add_enabled(!*running, theme::btn("Back")).clicked() {
                            back = true;
                        }
                    });
                });
                if back {
                    keep = false;
                    self.pending_modal = Some(Modal::Compare { c: c.clone(), paths: paths.clone(), pws: pws.clone() });
                }
            }
            Modal::Transfer { items, cands, dest, remove, running, err } => {
                let verb = if *remove { "Move" } else { "Copy" };
                let title = format!("{verb} {} to another database", plural(items.len(), "entry", "entries"));
                theme::modal(ctx, &title, |ui| {
                    ui.set_max_width(640.0);
                    egui::ScrollArea::vertical().max_height(140.0).auto_shrink([false, true]).show(ui, |ui| {
                        for (_, _, l) in items.iter() {
                            ui.label(RichText::new(format!("• {l}")).size(12.5));
                        }
                    });
                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        ui.label("Target:");
                        let sel = cands.get(*dest).map(|d| basename(d)).unwrap_or_else(|| "choose a database…".into());
                        egui::ComboBox::from_id_salt("xfer_dest").selected_text(sel).width(380.0).show_ui(ui, |ui| {
                            for (i, c) in cands.iter().enumerate() {
                                ui.selectable_value(dest, i, format!("{}  ·  {}", basename(c), pretty_dir(&dirname(c))));
                            }
                        });
                    });
                    ui.add_space(4.0);
                    ui.label(
                        RichText::new(if *remove {
                            "Entries arrive as new ones (with attachments and history); if the target already has the same entry, the original stays too. Only after writing and reopening the target do I remove them from the source (recycle bin of its database, if enabled)."
                        } else {
                            "Entries arrive as new ones (with attachments and history); if the target already has the same entry, the original stays too. The source is not modified."
                        })
                        .color(p.muted),
                    );
                    ui.label(RichText::new("Before writing I save a copy of the modified files in the same folder (….before-merge-<date>.old.kdbx). If anything goes wrong I put it back. Groups are recreated with the same name; if the target has a group with the same name but a different identity, you will find two.").color(p.muted).size(12.0));
                    if !err.is_empty() {
                        ui.colored_label(p.danger, err.as_str());
                        if err.contains("Quit KeePassXC") && ui.add(theme::btn("Quit KeePassXC")).clicked() {
                            let (tx, cx) = (self.tx.clone(), ctx.clone());
                            std::thread::spawn(move || {
                                let _ = tx.send(Msg::KpxClosed(ops::quit_kpx()));
                                cx.request_repaint();
                            });
                        }
                    }
                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        let ready = *dest < cands.len() && !*running;
                        if ui.add_enabled(ready, theme::primary(p, if *running { "Working…" } else { verb })).clicked() {
                            *running = true;
                            err.clear();
                            let target = cands[*dest].clone();
                            let (items, remove, v, tx, cx) = (items.clone(), *remove, self.vault.clone(), self.tx.clone(), ctx.clone());
                            std::thread::spawn(move || {
                                let r = run_transfer(&v, &target, &items, remove);
                                let _ = tx.send(Msg::Transferred(r));
                                cx.request_repaint();
                            });
                        }
                        if *running {
                            ui.spinner();
                        }
                        if ui.add_enabled(!*running, theme::btn("Cancel")).clicked() {
                            keep = false;
                        }
                    });
                });
            }
            Modal::Orphans(list) => {
                theme::modal(ctx, "Passwords of missing databases", |ui| {
                    ui.label("The vault holds passwords of files that no longer exist:");
                    egui::ScrollArea::vertical().max_height(220.0).show(ui, |ui| {
                        for p in list.iter() {
                            ui.label(format!("• {} ({})", basename(p), pretty_dir(&dirname(p))));
                        }
                    });
                    ui.horizontal(|ui| {
                        if ui.add(theme::danger(p, "Delete from the vault")).clicked() {
                            self.spawn_remove(ctx, list.clone());
                            keep = false;
                        }
                        if ui.add(theme::btn("Keep them")).clicked() {
                            keep = false;
                        }
                    });
                });
            }
        }
        if keep && matches!(self.modal, Modal::None) {
            self.modal = modal;
        }
        if let Some(t) = self.pending_then.take() {
            self.run_then(t);
        }
        // actions that show passwords in clear text: they always go through the master password confirmation
        if let Some(t) = self.pending_auth.take() {
            self.authed(t);
        }
        if let Some(m) = self.pending_modal.take() {
            self.modal = m;
            self.focus_pending = true;
        }
        if let Some((p, t, force)) = self.pending_rename.take() {
            self.start_rename(ctx, p, t, !force, force, false);
        }
        if let Some(paths) = self.pending_place.take() {
            self.place_in_vault(ctx, paths);
        }
        if let Some(path) = self.pending_open_one.take() {
            self.start_open(ctx, vec![path]);
        }
        if std::mem::take(&mut self.pending_rules) {
            self.apply(ctx, Act::ApplyRules);
        }
        if let Some((a, g, s)) = self.pending_finish.take() {
            self.finish_open_pw(ctx, a, g, s);
        }
        if let Some((p, g, r, n, s)) = self.pending_open.take() {
            self.open_selected(ctx, p, g, r, n, s);
        }
    }
}

fn compare_ui(ui: &mut egui::Ui, p: Pal, c: &kdb::Compare) {
    ui.set_width(780.0);
    let (verdict, col, icon) = match c.verdict {
        "same" => ("The two databases have the same content.".to_string(), p.ok, "✔"),
        "keepB" => (format!("Everything in A is already in B, and B is more recent: you can keep {}.", c.b.name), p.ok, "✔"),
        "keepA" => (format!("Everything in B is already in A, and A is more recent: you can keep {}.", c.a.name), p.ok, "✔"),
        _ => ("Each has something the other lacks: do not delete one without merging them in KeePassXC.".to_string(), p.warn, "⚠"),
    };
    theme::banner(ui, col, icon, &verdict);
    ui.add_space(10.0);
    ui.columns(2, |cols| {
        for (ui, (tag, s)) in cols.iter_mut().zip([("A", &c.a), ("B", &c.b)]) {
            theme::card(p).inner_margin(Margin::same(14)).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    theme::pill(ui, tag, p.accent);
                    ui.add(egui::Label::new(RichText::new(&s.name).strong()).truncate());
                });
                ui.add_space(4.0);
                egui::Grid::new(("side", tag)).num_columns(2).spacing([16.0, 4.0]).show(ui, |ui| {
                    for (k, v) in [("Entries", s.entries.to_string()), ("Last entry change", fmt_time(s.lastchange)), ("File modified", fmt_time(s.mtime))] {
                        ui.label(RichText::new(k).color(p.muted));
                        ui.label(v);
                        ui.end_row();
                    }
                });
            });
        }
    });
    ui.add_space(8.0);
    ui.horizontal_wrapped(|ui| {
        theme::pill(ui, format!("{} identical", c.same), p.ok);
        theme::pill(ui, format!("{} only in A", c.only_a.len()), p.blue);
        theme::pill(ui, format!("{} only in B", c.only_b.len()), p.purple);
        theme::pill(ui, format!("{} different", c.diffs.len()), p.warn);
    });
    ui.add_space(6.0);
    egui::ScrollArea::vertical().max_height(300.0).auto_shrink([false, true]).show(ui, |ui| {
        let list = |ui: &mut egui::Ui, t: &str, l: &[kdb::Listed]| {
            if l.is_empty() {
                return;
            }
            egui::CollapsingHeader::new(RichText::new(format!("{t} ({})", l.len())).strong()).id_salt(t).show(ui, |ui| {
                for e in l {
                    ui.horizontal(|ui| {
                        ui.label(&e.label);
                        ui.label(RichText::new(&e.user).color(p.muted));
                        ui.label(RichText::new(fmt_time(e.lm)).color(p.muted).size(11.5));
                    });
                }
            });
        };
        list(ui, "Only in A", &c.only_a);
        list(ui, "Only in B", &c.only_b);
        if !c.diffs.is_empty() {
            egui::CollapsingHeader::new(RichText::new(format!("Different entries ({})", c.diffs.len())).strong()).show(ui, |ui| {
                for d in &c.diffs {
                    ui.horizontal_wrapped(|ui| {
                        ui.label(&d.a);
                        for f in &d.fields {
                            theme::pill(ui, f, p.warn);
                        }
                        match d.newer {
                            'A' => theme::pill(ui, "more recent: A", p.blue),
                            'B' => theme::pill(ui, "more recent: B", p.purple),
                            _ => ui.label(""),
                        };
                    });
                }
            });
        }
    });
}

/// Copies or moves the entries (grouped by source database) to the target. Runs in a thread.
fn run_transfer(v: &Mutex<Vault>, target: &str, items: &[(String, String, String)], remove: bool) -> Result<String, String> {
    let pw = |p: &str| v.lock().unwrap().get(p).ok_or_else(|| format!("password of {} not found in the vault", basename(p)));
    let pt = Zeroizing::new(pw(target)?);
    let mut by_src: std::collections::BTreeMap<&str, Vec<String>> = std::collections::BTreeMap::new();
    for (db, uuid, _) in items {
        if db == target {
            return Err("Some of the entries already belong to the target: remove them from the selection.".into());
        }
        by_src.entry(db.as_str()).or_default().push(uuid.clone());
    }
    // before writing anything: every entry to move must be identifiable with certainty
    if remove {
        for (src, uuids) in &by_src {
            let ps = Zeroizing::new(pw(src)?);
            merge::remove_paths(src, &ps, uuids)?;
        }
    }
    let (mut copied, mut moved, mut backups) = (0, 0, 0);
    for (src, uuids) in by_src {
        let ps = Zeroizing::new(pw(src)?);
        let t = merge::transfer(target, src, &pt, &ps, &uuids, remove).map_err(|e| {
            if copied > 0 {
                format!("{e} (already done: {copied} entries from other databases)")
            } else {
                e
            }
        })?;
        copied += t.copied;
        moved += t.moved;
        backups += t.backups.len();
    }
    let what = if remove { format!("{} moved", plural(moved, "entry", "entries")) } else { format!("{} copied", plural(copied, "entry", "entries")) };
    Ok(format!("{what} to {}. Safety copies: {backups} (….before-merge-….old.kdbx next to the files).", basename(target)))
}
