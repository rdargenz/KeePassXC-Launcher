//! Messages (`Msg`) from background threads, applied to the state.
use super::*;

impl App {
    pub(super) fn poll(&mut self, ctx: &egui::Context) {
        while let Ok(m) = self.rx.try_recv() {
            match m {
                Msg::Rows(r) => {
                    self.refreshing = false;
                    let keep: HashSet<&String> = r.iter().map(|x| &x.path).collect();
                    self.sel.retain(|p| keep.contains(p));
                    self.rows = r;
                    self.recount();
                    let paths: Vec<String> = self.rows.iter().filter(|r| !r.excluded()).map(|r| r.path.clone()).collect();
                    let done = clients::apply_rules(&paths);
                    if !done.is_empty() {
                        self.reload_clients();
                        self.say(tf!("Wallet rules: {} assigned.", plural(done.len(), "database", "databases")));
                        self.place_in_vault(ctx, done);
                    }
                    if self.unlocked() && self.index.is_none() {
                        self.start_index(ctx);
                    }
                }
                Msg::Scanned(n) => {
                    self.scanning = false;
                    self.say(tf!("Search finished: {} found.", plural(n, "database", "databases")));
                    self.refresh(ctx);
                }
                Msg::VaultReady(r) => {
                    self.busy = false;
                    match r {
                        Ok(v) => {
                            *self.vault.lock().unwrap() = v;
                            self.modal = Modal::None;
                            self.skip_vault = false;
                            self.last_activity = Instant::now();
                            self.reauth_until = Instant::now() + REAUTH;
                            self.refresh(ctx);
                            if let Some(p) = self.after_unlock.take() {
                                self.start_open(ctx, p);
                            }
                        }
                        Err(e) => match &mut self.modal {
                            Modal::Create { err, .. } => *err = e,
                            Modal::Unlock { pw, err } => {
                                *err = e;
                                pw.clear();
                            }
                            _ => self.fail(e),
                        },
                    }
                }
                Msg::Reauth(ok) => {
                    self.busy = false;
                    let then = match &mut self.modal {
                        Modal::Reauth { then, .. } if ok => Some(then.clone()),
                        Modal::Reauth { pw, err, .. } => {
                            *err = tr("Wrong master password.").into();
                            pw.clear();
                            None
                        }
                        _ => None,
                    };
                    if let Some(t) = then {
                        self.modal = Modal::None;
                        self.reauth_until = Instant::now() + REAUTH;
                        self.run_then(t);
                    }
                }
                Msg::Update(r, manual) => {
                    self.checking_update = false;
                    match r {
                        Ok(Some(rel)) => {
                            if manual || self.update.as_ref().map(|u| u.version != rel.version).unwrap_or(true) {
                                self.say(tf!("Version {} is available (running {}).", rel.version, update::VERSION));
                            }
                            self.update = Some(rel);
                        }
                        Ok(None) => {
                            self.update = None;
                            if manual {
                                self.say(tf!("You already have the latest version ({}).", update::VERSION));
                            }
                        }
                        Err(e) => {
                            if manual {
                                self.fail(tf!("Update check failed: {}", e));
                            }
                            config::log(&format!("update check: {e}"));
                        }
                    }
                }
                Msg::UpdateReady(r) => match r {
                    Ok(app) => {
                        // shuts everything down cleanly: passwords out of memory, then restart
                        self.vault.lock().unwrap().lock();
                        match update::apply_and_restart(&app) {
                            Ok(()) => std::process::exit(0),
                            Err(e) => {
                                self.updating = false;
                                self.fail(e);
                            }
                        }
                    }
                    Err(e) => {
                        self.updating = false;
                        self.fail(e);
                    }
                },
                Msg::Restored(r) => {
                    match r {
                        Ok(k) => {
                            self.say(tf!("Backup restored ({} files). Unlock the vault.", k));
                            if Vault::exists() {
                                self.modal = Modal::Unlock { pw: String::new(), err: String::new() };
                                self.focus_pending = true;
                            }
                        }
                        Err(e) => self.fail(tf!("Restore failed: {}", e)),
                    }
                    self.refresh(ctx);
                }
                Msg::RestoredDb(r) => {
                    match r {
                        Ok((d, 0)) => self.say(tf!("{} restored.", plural(d, "database", "databases"))),
                        Ok((d, s)) => self.fail(tf!("{} restored, {} skipped (missing path, file already present or no safety copy).", plural(d, "database", "databases"), s)),
                        Err(e) => self.fail(tf!("Database restore failed: {}", e)),
                    }
                    self.refresh(ctx);
                    self.drop_index();
                    self.start_index(ctx);
                }
                Msg::Indexed(ix) => {
                    self.indexing = false;
                    if self.unlocked() {
                        let present: HashSet<(String, String)> = ix.items.iter().map(|i| (i.db.clone(), i.uuid.clone())).collect();
                        self.entry_sel.retain(|k| present.contains(k));
                        self.health = Some(Arc::new(index::health(&ix)));
                        self.index = Some(Arc::new(ix));
                    }
                }
                Msg::Verified(r, manual) => {
                    self.reload_backups();
                    match r {
                        Ok(d) => {
                            if manual {
                                self.say(tf!("Backup verified: {}.", d));
                            }
                        }
                        Err(e) => self.fail(tf!("Backup check failed: {}", e)),
                    }
                }
                Msg::Hotkey => {
                    ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
                    ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
                    ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
                    if matches!(self.modal, Modal::None) {
                        self.modal = Modal::Quick { q: String::new(), sel: 0 };
                        self.focus_pending = true;
                    }
                }
                Msg::Placed(r) => {
                    if let Err(e) = r {
                        self.fail(tf!("Vault not reorganized by wallet: {}", e));
                    }
                }
                Msg::BackupDone(r, manual) => {
                    self.backup_running = false;
                    match r {
                        Ok(Some(p)) => {
                            if manual {
                                self.say(tf!("Backup created: {}.", p.file_name().map(|x| x.to_string_lossy().into_owned()).unwrap_or_default()));
                            }
                            // restore test right after every backup
                            self.spawn_verify(ctx, p, false);
                        }
                        Ok(None) => {
                            if manual {
                                self.fail(tr("Choose the backup folder first (Vault tab)."));
                            }
                        }
                        Err(e) => self.fail(tf!("Backup failed: {}", e)),
                    }
                    self.reload_backups();
                }
                Msg::Removed(r) => {
                    match r {
                        Ok(0) => self.say(tr("No saved password for the chosen databases.")),
                        Ok(k) => {
                            config::log(&format!("removed {k} passwords from the vault"));
                            self.say(tf!("Passwords removed from the vault: {}.", k));
                        }
                        Err(e) => self.fail(e),
                    }
                    self.refresh(ctx);
                }
                Msg::MasterChanged(r) => {
                    self.busy = false;
                    match r {
                        Ok(()) => {
                            if matches!(self.modal, Modal::ChangeMaster { .. }) {
                                self.modal = Modal::None;
                            }
                            self.say(tr("Master password changed."));
                        }
                        Err(e) => match &mut self.modal {
                            Modal::ChangeMaster { err, .. } => *err = e,
                            _ => self.fail(e),
                        },
                    }
                }
                Msg::Renamed { r, src, text, undo } => {
                    match r {
                        Ok(RenameOutcome::NeedsClose) => {
                            self.modal = Modal::NeedsClose { path: src, text };
                        }
                        Ok(RenameOutcome::Done { dst, warn }) => {
                            if undo {
                                self.status = (tf!("Name restored: {}.{}", basename(&dst), warn), false);
                            } else {
                                self.status = (tf!("Renamed to {}.{}", basename(&dst), warn), false);
                                self.undo_rename = Some((dst.clone(), basename(&src)));
                            }
                            self.sel.clear();
                            self.sel.insert(dst);
                        }
                        Err(e) => self.fail(e),
                    }
                    self.refresh(ctx);
                }
                Msg::Open { r, paths, restart, given, skip } => match r {
                    Ok(OpenOutcome::Done(m)) => {
                        self.say(m);
                        self.refresh(ctx);
                    }
                    Ok(OpenOutcome::NeedsRestart) => {
                        self.status = (String::new(), false);
                        self.modal = Modal::Restart { paths, given, skip };
                    }
                    Ok(OpenOutcome::Stale(stale)) => {
                        self.status = (String::new(), false);
                        self.modal = Modal::Stale { paths, stale, restart, given }
                    }
                    Err(e) => self.fail(e),
                },
                Msg::OpenPwChecked { path, ok } => {
                    self.busy = false;
                    let mut finish = None;
                    if let Modal::OpenPw { all, queue, given, to_save, pw, save, err } = &mut self.modal {
                        if queue.first() == Some(&path) {
                            match ok {
                                Ok(true) => {
                                    given.insert(path.clone(), pw.clone());
                                    if *save {
                                        to_save.push((path, pw.clone()));
                                    }
                                    queue.remove(0);
                                    pw.clear();
                                    err.clear();
                                    self.focus_pending = true;
                                    if queue.is_empty() {
                                        finish = Some((std::mem::take(all), std::mem::take(given), std::mem::take(to_save)));
                                    }
                                }
                                Ok(false) => {
                                    *err = tr("Wrong password: it does not open this database.").into();
                                    pw.clear();
                                }
                                Err(e) => *err = tf!("Cannot read the file: {}", e),
                            }
                        }
                    }
                    if let Some((a, g, s)) = finish {
                        self.modal = Modal::None;
                        self.finish_open_pw(ctx, a, g, s);
                    }
                }
                Msg::PwSaved { saved, failed, errors, unverified } => {
                    if saved > 0 {
                        self.index = None;
                        self.start_index(ctx);
                    }
                    let mut parts = Vec::new();
                    if saved > 0 {
                        parts.push(tf!("Password saved in the vault for {}.", plural(saved, "database", "databases")));
                        if unverified {
                            parts.push(tr("Saved without verification.").into());
                        }
                    }
                    if !failed.is_empty() {
                        parts.push(tf!("Does not open the database, so not saved: {}.", failed.join(", ")));
                    }
                    if !errors.is_empty() {
                        parts.push(tf!("Cannot read: {}.", errors.join(", ")));
                    }
                    let bad = !failed.is_empty() || !errors.is_empty();
                    self.status = (parts.join(" "), bad);
                    self.refresh(ctx);
                }
                Msg::MergePreview(r) => {
                    if let Modal::Merge { changes, err, .. } = &mut self.modal {
                        match r {
                            Ok(v) => *changes = Some(v),
                            Err(e) => {
                                *changes = Some(vec![]);
                                *err = e;
                            }
                        }
                    }
                }
                Msg::TransferGroups(d, r) => {
                    if let Modal::Transfer { groups, dest, .. } = &mut self.modal {
                        if *dest == d {
                            groups.loading = false;
                            match r {
                                Ok(l) => groups.list = l,
                                Err(e) => groups.err = e,
                            }
                        }
                    }
                }
                Msg::Transferred(r) => match r {
                    Ok(msg) => {
                        self.modal = Modal::None;
                        self.entry_sel.clear();
                        self.refresh(ctx);
                        self.drop_index();
                        self.start_index(ctx);
                        self.status = (msg, false);
                    }
                    Err(e) => {
                        if let Modal::Transfer { running, err, .. } = &mut self.modal {
                            *running = false;
                            *err = e;
                        }
                    }
                },
                Msg::KpxClosed(ok) => {
                    if let Modal::Transfer { err, .. } = &mut self.modal {
                        *err = if ok { String::new() } else { tr("KeePassXC did not quit (maybe it has unsaved changes): close it by hand.").into() };
                    }
                    if let Modal::Merge { err, .. } = &mut self.modal {
                        *err = if ok { String::new() } else { tr("KeePassXC did not quit (maybe it has unsaved changes): close it by hand.").into() };
                    }
                }
                Msg::Merged(r) => {
                    let mut again = None;
                    if let Modal::Merge { running, err, paths, pws, target, .. } = &mut self.modal {
                        *running = false;
                        match r {
                            Ok((msg, backup)) => {
                                let name = backup.file_name().map(|x| x.to_string_lossy().into_owned()).unwrap_or_default();
                                let done = tf!("Merge completed in {}: {}. Safety copy: {}.", basename(&paths[*target]), msg, name);
                                again = Some((paths.clone(), pws.iter().map(|p| p.to_string()).collect::<Vec<_>>(), done));
                            }
                            Err(e) => *err = e,
                        }
                    }
                    if let Some((paths, given, done)) = again {
                        // runs the comparison again: it must come out aligned
                        self.start_compare(ctx, paths, given);
                        self.refresh(ctx);
                        self.start_index(ctx);
                        self.status = (done, false);
                    }
                }
                Msg::Compare(r, paths) => match r {
                    Ok(CmpRes::Done(c, pws)) => {
                        if !self.status.1 && self.status.0 == tr("Comparing…") {
                            self.status = (String::new(), false);
                        }
                        if std::mem::take(&mut self.merge_direct) {
                            // straight to the merge window: target = first path, source = second; preview computed in the background
                            let (t, s, pt, ps) = (paths[0].clone(), paths[1].clone(), pws[0].clone(), pws[1].clone());
                            let (tx, cx) = (self.tx.clone(), ctx.clone());
                            std::thread::spawn(move || {
                                let _ = tx.send(Msg::MergePreview(merge::preview_full(&t, &s, &pt, &ps)));
                                cx.request_repaint();
                            });
                            self.modal = Modal::Merge { mode: merge::Mode::Full, target: 0, c, paths, pws, changes: None, running: false, err: String::new() };
                        } else {
                            self.modal = Modal::Compare { c, paths, pws }
                        }
                    }
                    Ok(CmpRes::Need(bad)) => {
                        self.merge_direct = false;
                        self.status = (String::new(), false);
                        self.modal = Modal::ComparePw { paths, pw: vec![String::new(), String::new()], bad };
                        self.focus_pending = true;
                    }
                    Err(e) => {
                        self.merge_direct = false;
                        self.fail(e)
                    }
                },
                Msg::Orphans(removed, orph) => {
                    self.say(tf!("Refreshed: {} removed from the lists.", plural(removed, "reference", "references")));
                    if !orph.is_empty() {
                        self.modal = Modal::Orphans(orph);
                    }
                    self.scan(ctx);
                    self.refresh(ctx);
                }
                Msg::Migrated(n, paths) => {
                    self.say(tf!("Imported {} from the Keychain.", plural(n, "password", "passwords")));
                    self.migrated = paths;
                    self.refresh(ctx);
                }
            }
        }
    }
}
