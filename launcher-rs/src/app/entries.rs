//! Entry search, password health and tidy-up (they use the in-memory index).
use super::*;

// ---------- search, tidy-up, password health ----------
impl App {
    pub(super) fn start_index(&mut self, ctx: &egui::Context) {
        if self.indexing || !self.unlocked() {
            return;
        }
        let list: Vec<(String, String)> = {
            let v = self.vault.lock().unwrap();
            self.rows.iter().filter(|r| !r.excluded()).filter_map(|r| v.get(&r.path).map(|pw| (r.path.clone(), pw))).collect()
        };
        if list.is_empty() {
            return;
        }
        self.indexing = true;
        let (tx, c) = (self.tx.clone(), ctx.clone());
        std::thread::spawn(move || {
            let _ = tx.send(Msg::Indexed(index::build(list)));
            c.request_repaint();
        });
    }

    pub(super) fn drop_index(&mut self) {
        self.index = None;
        self.health = None;
    }

    pub(super) fn client_label(&self, path: &str) -> String {
        self.assign.get(path).map(|n| n.replace('/', " › ")).unwrap_or_default()
    }

    pub(super) fn need_index_ui(&mut self, ui: &mut egui::Ui, p: Pal) -> bool {
        if !self.unlocked() {
            theme::card(p).show(ui, |ui| {
                ui.set_width(ui.available_width());
                theme::empty_state(ui, p, "🔒", tr("Vault locked"), tr("Unlock the vault: the saved passwords are needed to read the entries of the databases."));
                ui.vertical_centered(|ui| {
                    if ui.add(theme::primary(p, tr("🔓  Unlock…"))).clicked() {
                        self.open_vault_modal();
                    }
                });
            });
            return false;
        }
        if self.index.is_none() {
            theme::card(p).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.vertical_centered(|ui| {
                    ui.add_space(30.0);
                    ui.spinner();
                    ui.label(RichText::new(tr("Reading the entries of the databases with a saved password…")).color(p.muted));
                    ui.add_space(30.0);
                });
            });
            return false;
        }
        true
    }

    pub(super) fn index_status(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, p: Pal) {
        if let Some(ix) = &self.index {
            let mut t = tf!("{} entries in {} databases · updated {}", ix.items.len(), ix.dbs, fmt_time(ix.built));
            if !ix.errors.is_empty() {
                t.push_str(&tf!(" · {} not read", ix.errors.len()));
            }
            let errs = ix.errors.iter().map(|(d, e)| format!("{}: {e}", basename(d))).collect::<Vec<_>>().join("\n");
            ui.horizontal(|ui| {
                let l = ui.label(RichText::new(t).size(12.0).color(p.muted));
                if !errs.is_empty() {
                    l.on_hover_text(errs);
                }
                if self.indexing {
                    ui.spinner();
                } else if ui.add(egui::Button::new(RichText::new(tr("↻ Refresh index")).size(12.0).color(p.accent_text)).frame(false)).clicked() {
                    self.start_index(ctx);
                }
            });
        }
    }

    pub(super) fn entries_table(&self, ui: &mut egui::Ui, p: Pal, ids: &[usize], acts: &mut Vec<Act>, salt: &str) {
        let Some(ix) = &self.index else { return };
        let head = |ui: &mut egui::Ui, t: &str| {
            ui.label(RichText::new(t.to_uppercase()).size(11.0).strong().color(p.muted));
        };
        let sel = salt == "search";
        let mut tb = TableBuilder::new(ui)
            .id_salt(salt)
            .striped(false)
            .resizable(true)
            .auto_shrink([false, true])
            .max_scroll_height(520.0)
            .sense(egui::Sense::click())
            .cell_layout(egui::Layout::left_to_right(egui::Align::Center));
        if sel {
            tb = tb.column(Column::exact(28.0));
        }
        tb.column(Column::initial(220.0).clip(true))
            .column(Column::initial(150.0).clip(true))
            .column(Column::initial(200.0).clip(true))
            .column(Column::initial(170.0).clip(true))
            .column(Column::initial(190.0).clip(true))
            .column(Column::initial(130.0).clip(true))
            .column(Column::remainder())
            .header(28.0, |mut h| {
                if sel {
                    h.col(|_| {});
                }
                for t in [tr("Title"), tr("User"), "URL", tr("Group"), "Database", "Wallet", ""] {
                    h.col(|ui| head(ui, t));
                }
            })
            .body(|body| {
                body.rows(32.0, ids.len(), |mut row| {
                    let it = &ix.items[ids[row.index()]];
                    if sel {
                        row.col(|ui| {
                            let mut c = self.entry_sel.contains(&(it.db.clone(), it.uuid.clone()));
                            if ui.checkbox(&mut c, "").changed() {
                                acts.push(Act::SelEntry(it.db.clone(), it.uuid.clone(), c));
                            }
                        });
                    }
                    row.col(|ui| {
                        ui.add(egui::Label::new(RichText::new(if it.title.is_empty() { tr("(untitled)") } else { &it.title }).strong()).truncate());
                    });
                    row.col(|ui| {
                        ui.add(egui::Label::new(&it.user).truncate());
                    });
                    row.col(|ui| {
                        ui.add(egui::Label::new(RichText::new(&it.url).color(p.muted)).truncate()).on_hover_text(&it.url);
                    });
                    row.col(|ui| {
                        ui.add(egui::Label::new(RichText::new(&it.group).color(p.muted)).truncate());
                    });
                    row.col(|ui| {
                        ui.add(egui::Label::new(basename(&it.db)).truncate()).on_hover_text(&it.db);
                    });
                    row.col(|ui| {
                        ui.add(egui::Label::new(RichText::new(self.client_label(&it.db)).color(p.teal)).truncate());
                    });
                    row.col(|ui| {
                        if ui.add(theme::btn(tr("▶ Open"))).on_hover_text(tr("Open the database in KeePassXC")).clicked() {
                            acts.push(Act::Open(vec![it.db.clone()]));
                        }
                    });
                    if row.response().double_clicked() {
                        acts.push(Act::Open(vec![it.db.clone()]));
                    }
                });
            });
    }

    pub(super) fn search_page(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, p: Pal, acts: &mut Vec<Act>) {
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                theme::page_header(ui, p, tr("Search entries"), tr("Title, user, URL or group across all databases with a password in the vault. Shortcut anywhere: ⌥⌘K."));
            });
        });
        ui.add_space(12.0);
        if !self.need_index_ui(ui, p) {
            return;
        }
        let r = ui.add(egui::TextEdit::singleline(&mut self.entry_q).hint_text(tr("🔍  E.g. \"vpn admin\", \"billing portal\", \"john.smith\"")).desired_width(f32::INFINITY).margin(Margin::symmetric(12, 9)));
        if self.focus_pending {
            r.request_focus();
            self.focus_pending = false;
        }
        self.index_status(ui, ctx, p);
        ui.add_space(8.0);
        let ids = self.index.as_ref().map(|ix| index::search(ix, &self.entry_q, 500)).unwrap_or_default();
        theme::card(p).inner_margin(Margin::symmetric(8, 6)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            if self.entry_q.trim().is_empty() {
                theme::empty_state(ui, p, "🔍", tr("Type what you are looking for"), tr("Several words = all of them must appear in the entry."));
            } else if ids.is_empty() {
                theme::empty_state(ui, p, "🤷", tr("No entry found"), tr("Try fewer words or part of the name."));
            } else {
                ui.horizontal_wrapped(|ui| {
                    ui.label(RichText::new(tf!("{} results{}", ids.len(), if ids.len() == 500 { tr(" (first 500)") } else { "" })).color(p.muted).size(12.0));
                    if let Some(ix) = &self.index {
                        let keys: Vec<(String, String)> = ids.iter().map(|i| (ix.items[*i].db.clone(), ix.items[*i].uuid.clone())).collect();
                        if ui.add(egui::Button::new(RichText::new(tr("Select all")).size(12.0).color(p.accent_text)).frame(false)).clicked() {
                            acts.push(Act::SelEntries(keys, true));
                        }
                    }
                    let n = self.entry_sel.len();
                    if n > 0 {
                        theme::pill(ui, tf!("{} selected", n), p.accent);
                        if ui.add(theme::btn(tr("Copy to…"))).on_hover_text(tr("Copies the selected entries to another database. If the target already has the entry, the original stays too (duplicated).")).clicked() {
                            acts.push(Act::Transfer(false));
                        }
                        if ui.add(theme::btn(tr("Move to…"))).on_hover_text(tr("Copies the entries to another database and removes them from the source (they go to the recycle bin of its database, if enabled).")).clicked() {
                            acts.push(Act::Transfer(true));
                        }
                        if ui.add(egui::Button::new(RichText::new(tr("Deselect")).size(12.0).color(p.accent_text)).frame(false)).clicked() {
                            acts.push(Act::SelEntries(self.entry_sel.iter().cloned().collect(), false));
                        }
                    }
                });
                self.entries_table(ui, p, &ids, acts, "search");
            }
        });
    }

    pub(super) fn health_page(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, p: Pal, acts: &mut Vec<Act>) {
        theme::page_header(ui, p, tr("Password health"), tr("Reused, weak or empty passwords and expired entries across all databases with a password in the vault. Strength is an estimate."));
        ui.add_space(12.0);
        if !self.need_index_ui(ui, p) {
            return;
        }
        self.index_status(ui, ctx, p);
        let (Some(ix), Some(h)) = (self.index.clone(), self.health.clone()) else { return };
        let reused_n: usize = h.reused.iter().map(Vec::len).sum();
        ui.horizontal_wrapped(|ui| {
            theme::pill(ui, tf!("{} entries with reused passwords ({} groups)", reused_n, h.reused.len()), p.danger);
            theme::pill(ui, tf!("{} weak", h.weak.len()), p.warn);
            theme::pill(ui, tf!("{} empty", h.empty.len()), p.muted);
            theme::pill(ui, tf!("{} expired", h.expired.len()), p.danger);
            theme::pill(ui, tf!("{} expiring (30 days)", h.expiring.len()), p.orange);
        });
        ui.add_space(8.0);
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            // summary per wallet
            let mut per: std::collections::BTreeMap<String, [usize; 4]> = std::collections::BTreeMap::new();
            let reused: HashSet<usize> = h.reused.iter().flatten().copied().collect();
            for (i, it) in ix.items.iter().enumerate() {
                let c = per.entry(self.assign.get(&it.db).cloned().unwrap_or_else(|| tr("(no wallet)").into())).or_default();
                c[0] += 1;
                c[1] += reused.contains(&i) as usize;
                c[2] += h.weak.contains(&i) as usize;
                c[3] += h.expired.contains(&i) as usize;
            }
            theme::section(ui, p, tr("Per wallet"));
            theme::card(p).show(ui, |ui| {
                ui.set_width(ui.available_width());
                egui::Grid::new("health_clients").striped(true).spacing([24.0, 6.0]).show(ui, |ui| {
                    for t in ["Wallet", tr("Entries"), tr("Reused"), tr("Weak"), tr("Expired")] {
                        ui.label(RichText::new(t).strong().color(p.muted));
                    }
                    ui.end_row();
                    for (c, v) in &per {
                        ui.label(c.replace('/', " › "));
                        ui.label(v[0].to_string());
                        for (k, col) in [(v[1], p.danger), (v[2], p.warn), (v[3], p.danger)] {
                            ui.label(RichText::new(k.to_string()).color(if k > 0 { col } else { p.muted }));
                        }
                        ui.end_row();
                    }
                });
            });
            ui.add_space(12.0);
            let section = |ui: &mut egui::Ui, title: String, ids: &[usize], open: bool, acts: &mut Vec<Act>, salt: &str| {
                if ids.is_empty() {
                    return;
                }
                egui::CollapsingHeader::new(RichText::new(title).strong()).id_salt(salt).default_open(open).show(ui, |ui| {
                    self.entries_table(ui, p, ids, acts, salt);
                });
            };
            if !h.reused.is_empty() {
                egui::CollapsingHeader::new(RichText::new(tf!("Reused passwords ({} groups)", h.reused.len())).strong()).id_salt("reused").default_open(true).show(ui, |ui| {
                    for (gi, g) in h.reused.iter().enumerate().take(100) {
                        let dbs: HashSet<&str> = g.iter().map(|&i| ix.items[i].db.as_str()).collect();
                        ui.label(RichText::new(tf!("Same password in {} entries ({} databases)", g.len(), dbs.len())).color(p.danger));
                        self.entries_table(ui, p, g, acts, &format!("reused{gi}"));
                        ui.add_space(6.0);
                    }
                });
            }
            section(ui, tf!("Weak passwords ({})", h.weak.len()), &h.weak, false, acts, "weak");
            section(ui, tf!("Empty passwords ({})", h.empty.len()), &h.empty, false, acts, "empty");
            section(ui, tf!("Expired entries ({})", h.expired.len()), &h.expired, true, acts, "expired");
            section(ui, tf!("Expiring in the next 30 days ({})", h.expiring.len()), &h.expiring, true, acts, "expiring");
        });
    }

    /// Groups of identical files (same sha256), each one sorted.
    pub(super) fn identical_groups(&self) -> Vec<Vec<String>> {
        let present: HashSet<&String> = self.rows.iter().filter(|r| !r.excluded()).map(|r| &r.path).collect();
        let mut set: std::collections::BTreeSet<Vec<String>> = Default::default();
        for r in self.rows.iter().filter(|r| !r.excluded() && !r.twin_paths.is_empty()) {
            let mut g: Vec<String> = std::iter::once(r.path.clone()).chain(r.twin_paths.iter().cloned()).filter(|x| present.contains(x)).collect();
            g.sort();
            g.dedup();
            if g.len() > 1 {
                set.insert(g);
            }
        }
        set.into_iter().collect()
    }

    /// Which file to keep from an identical group: with a wallet, with a password, not .old, most recent.
    pub(super) fn best_of(&self, g: &[String]) -> String {
        g.iter()
            .max_by_key(|x| {
                let r = self.row_by_path(x);
                (
                    self.assign.contains_key(*x),
                    r.map(|r| r.pw).unwrap_or(false),
                    !x.to_lowercase().ends_with(".old.kdbx"),
                    r.map(|r| r.mtime).unwrap_or(0),
                )
            })
            .cloned()
            .unwrap_or_default()
    }

    pub(super) fn cleanup_issues(&self) -> usize {
        let limit = now() - self.old_days as i64 * 86_400;
        self.identical_groups().len()
            + scan::conflicts(&self.rows).len()
            + self.rows.iter().filter(|r| !r.excluded() && is_old_file(r) && r.mtime < limit).count()
    }

    pub(super) fn cleanup_page(&mut self, ui: &mut egui::Ui, p: Pal, acts: &mut Vec<Act>) {
        theme::page_header(ui, p, tr("Tidy up"), tr("Identical copies, old copies and possible OneDrive conflicts. Everything goes to the app's Trash and can be restored."));
        ui.add_space(12.0);
        let groups = self.identical_groups();
        let conflicts = scan::conflicts(&self.rows);
        let limit = now() - self.old_days as i64 * 86_400;
        let olds: Vec<String> = self.rows.iter().filter(|r| !r.excluded() && is_old_file(r) && r.mtime < limit).map(|r| r.path.clone()).collect();
        // files that will go to the Trash
        let mut to_trash: Vec<String> = Vec::new();
        for g in &groups {
            let key = g.join("\n");
            if self.groups_on.contains(&key) {
                let keep = self.keep_choice.get(&key).cloned().unwrap_or_else(|| self.best_of(g));
                to_trash.extend(g.iter().filter(|x| **x != keep).cloned());
            }
        }
        to_trash.extend(olds.iter().filter(|x| self.old_sel.contains(*x)).cloned());
        to_trash.sort();
        to_trash.dedup();
        ui.horizontal(|ui| {
            if ui.add_enabled(!to_trash.is_empty(), theme::danger(p, tf!("🗑  Move to Trash ({})", to_trash.len()))).clicked() {
                acts.push(Act::Trash(to_trash.clone()));
            }
            ui.label(RichText::new(tr("Select the groups and copies to tidy up, then confirm.")).color(p.muted));
        });
        ui.add_space(8.0);
        let file_line = |ui: &mut egui::Ui, path: &str, me: &App| {
            let r = me.row_by_path(path);
            ui.label(RichText::new(basename(path)).strong());
            ui.add(egui::Label::new(RichText::new(pretty_dir(&dirname(path))).color(p.muted).size(12.0)).truncate()).on_hover_text(path);
            if let Some(r) = r {
                ui.label(RichText::new(fmt_time(r.mtime)).size(12.0).color(p.muted));
                if r.pw {
                    theme::pill(ui, "🔑", p.ok);
                }
            }
            let c = me.client_label(path);
            if !c.is_empty() {
                theme::pill(ui, c, p.teal);
            }
        };
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            theme::section(ui, p, &tf!("Identical copies ({})", groups.len()));
            theme::card(p).show(ui, |ui| {
                ui.set_width(ui.available_width());
                if groups.is_empty() {
                    ui.label(RichText::new(tr("No file with identical content.")).color(p.muted));
                }
                for (gi, g) in groups.iter().enumerate() {
                    if gi > 0 {
                        ui.separator();
                    }
                    let key = g.join("\n");
                    let mut on = self.groups_on.contains(&key);
                    if ui.checkbox(&mut on, RichText::new(tf!("{} identical copies of {}", g.len(), basename(&g[0]))).strong()).changed() {
                        if on {
                            self.groups_on.insert(key.clone());
                        } else {
                            self.groups_on.remove(&key);
                        }
                    }
                    let keep = self.keep_choice.get(&key).cloned().unwrap_or_else(|| self.best_of(g));
                    for x in g {
                        ui.horizontal(|ui| {
                            ui.add_space(24.0);
                            if ui.radio(*x == keep, "keep").clicked() {
                                self.keep_choice.insert(key.clone(), x.clone());
                            }
                            file_line(ui, x, self);
                        });
                    }
                }
            });
            ui.add_space(14.0);
            ui.horizontal(|ui| {
                theme::section(ui, p, &tf!("Old copies (.old.kdbx) older than"));
                ui.add(egui::DragValue::new(&mut self.old_days).range(0..=3650).suffix(tr(" days")));
            });
            theme::card(p).show(ui, |ui| {
                ui.set_width(ui.available_width());
                if olds.is_empty() {
                    ui.label(RichText::new(tr("No old copy beyond the limit.")).color(p.muted));
                } else if ui.button(tf!("Select all ({})", olds.len())).clicked() {
                    self.old_sel.extend(olds.iter().cloned());
                }
                for x in &olds {
                    ui.horizontal(|ui| {
                        let mut on = self.old_sel.contains(x);
                        if ui.checkbox(&mut on, "").changed() {
                            if on {
                                self.old_sel.insert(x.clone());
                            } else {
                                self.old_sel.remove(x);
                            }
                        }
                        file_line(ui, x, self);
                    });
                }
            });
            ui.add_space(14.0);
            theme::section(ui, p, &tf!("Possible conflicts ({})", conflicts.len()));
            theme::card(p).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.label(RichText::new(tr("Same name (even with \"(1)\", \"-MacName\", \"conflict\"…) but different content: compare them, or merge an older version into the most recent one.")).color(p.muted).size(12.0));
                if conflicts.is_empty() {
                    ui.label(RichText::new(tr("No conflict found.")).color(p.muted));
                }
                for (gi, g) in conflicts.iter().enumerate() {
                    ui.separator();
                    let paths: Vec<String> = g.iter().map(|&i| self.rows[i].path.clone()).collect();
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(tf!("{} versions of {}", paths.len(), basename(&paths[0]))).strong());
                        if ui.add(theme::primary(p, tr("⇄  Compare the two most recent"))).clicked() {
                            acts.push(Act::CompareFiles(vec![paths[0].clone(), paths[1].clone()]));
                        }
                    });
                    for (k, x) in paths.iter().enumerate() {
                        ui.horizontal(|ui| {
                            ui.add_space(24.0);
                            file_line(ui, x, self);
                            if k > 0 {
                                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                    if ui
                                        .add(theme::btn(tr("⤵  Merge into the most recent…")))
                                        .on_hover_text(tf!("Merges this file into {} (full KeePassXC merge, with a preview). This file is not modified.", basename(&paths[0])))
                                        .clicked()
                                    {
                                        acts.push(Act::MergeInto(vec![paths[0].clone(), x.clone()]));
                                    }
                                });
                            }
                        });
                    }
                    let _ = gi;
                }
            });
        });
    }
}
