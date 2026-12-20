//! Pages: database table, excluded, trash, vault.
use super::*;

impl App {
    pub(super) fn visible(&self) -> Vec<usize> {
        let q = self.search.to_lowercase();
        let mut v: Vec<usize> = self
            .rows
            .iter()
            .enumerate()
            .filter(|(_, r)| !r.excluded())
            .filter(|(_, r)| {
                q.is_empty() || [r.name.as_str(), r.alias.as_str(), r.path.as_str()].iter().any(|s| s.to_lowercase().contains(&q))
            })
            .filter(|(_, r)| match &self.client_filter {
                None => true,
                Some(ClientFilter::Unassigned) => !self.assign.contains_key(&r.path) && !is_old_file(r),
                Some(ClientFilter::Node(n)) => self.assign.get(&r.path).is_some_and(|x| clients::within(x, n)),
            })
            .filter(|(_, r)| match self.filter {
                Filter::All => true,
                Filter::WithPw => r.pw,
                Filter::WithoutPw => !r.pw && !is_old_file(r), // .old.kdbx copies do not need a password
                Filter::ToReview => !r.flags.is_empty(),
                Filter::Recent => r.used > 0,
            })
            .map(|(i, _)| i)
            .collect();
        if self.filter == Filter::Recent {
            v.sort_by_key(|&i| std::cmp::Reverse(self.rows[i].used));
        }
        v
    }

    pub(super) fn table_page(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, p: Pal, acts: &mut Vec<Act>) {
        let manage = self.tab == Tab::Manage;
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                if manage {
                    theme::page_header(ui, p, tr("Cleanup and management"), tr("Copies, backups and duplicates: compare, export, fix passwords and files."));
                } else {
                    theme::page_header(ui, p, "Databases", tr("Pick the databases and open them in KeePassXC, already unlocked if the password is in the vault."));
                }
            });
        });
        ui.add_space(14.0);
        ui.add(egui::TextEdit::singleline(&mut self.search).hint_text(tr("🔍  Search by name or path")).desired_width(f32::INFINITY).margin(Margin::symmetric(12, 9)));
        ui.add_space(12.0);
        let sel = self.selected_paths();

        let base: Vec<&Row> = self.rows.iter().filter(|r| !r.excluded()).collect();
        let counts = [
            (Filter::All, tr("All"), base.len()),
            (Filter::WithPw, tr("With password"), base.iter().filter(|r| r.pw).count()),
            (Filter::WithoutPw, tr("Without password"), base.iter().filter(|r| !r.pw && !is_old_file(r)).count()),
            (Filter::ToReview, tr("To review"), base.iter().filter(|r| !r.flags.is_empty()).count()),
            (Filter::Recent, tr("Recently used"), base.iter().filter(|r| r.used > 0).count()),
        ];
        ui.horizontal(|ui| {
            for (f, l, n) in counts {
                if theme::chip(ui, p, l, n, self.filter == f).clicked() {
                    self.filter = f;
                }
            }
            if let Some(cf) = self.client_filter.clone() {
                let label = match &cf {
                    ClientFilter::Node(n) => format!("🏢  {}   ✕", n.replace('/', " › ")),
                    ClientFilter::Unassigned => tr("🏢  No wallet   ✕").to_string(),
                };
                if ui
                    .add(
                        egui::Button::new(RichText::new(label).color(theme::on(p.teal)).size(12.5))
                            .fill(p.teal)
                            .stroke(egui::Stroke::NONE)
                            .corner_radius(CornerRadius::same(15))
                            .min_size(egui::vec2(0.0, 28.0)),
                    )
                    .on_hover_text(tr("Remove the wallet filter"))
                    .clicked()
                {
                    acts.push(Act::FilterClient(None));
                }
                if let ClientFilter::Node(n) = &cf {
                    let k = self.count_in(n);
                    if ui.add_enabled(k > 0, theme::primary(p, tf!("▶  Open all ({})", k))).clicked() {
                        acts.push(Act::OpenClient(n.clone()));
                    }
                }
            }
            // main action on the right of the filters
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let label = if sel.is_empty() { tr("▶  Open in KeePassXC").to_string() } else { tf!("▶  Open in KeePassXC ({})", sel.len()) };
                if ui.add_enabled(!sel.is_empty(), theme::primary(p, label).min_size(egui::vec2(0.0, 30.0))).clicked() {
                    acts.push(Act::Open(sel.clone()));
                }
            });
        });
        ui.add_space(10.0);

        ui.horizontal_wrapped(|ui| {
            if ui.add(theme::btn(tr("↺  Last selection"))).on_hover_text(tr("Select again the databases opened last time")).clicked() {
                self.sel = ops::last_selection().into_iter().collect();
            }
            if ui.add(theme::btn(tr("✚  Add file…"))).clicked() {
                if let Some(f) = rfd::FileDialog::new().set_title("Choose a KeePass database (.kdbx)").add_filter("KeePass", &["kdbx"]).pick_file() {
                    let f = f.to_string_lossy().into_owned();
                    let mut ex = read_lines(EXTRA);
                    if !ex.contains(&f) {
                        ex.push(f.clone());
                        write_lines(EXTRA, &ex);
                    }
                    self.sel.insert(f.clone());
                    self.say(tf!("Added {}.", basename(&f)));
                    self.refresh(ctx);
                }
            }
            ui.add_enabled_ui(!sel.is_empty(), |ui| {
                ui.menu_button("🏢  Wallet", |ui| self.client_menu(ui, &sel, acts));
            });
            if manage {
                ui.add_space(6.0);
                if ui.add_enabled(sel.len() == 2, theme::btn(tr("⇄  Compare"))).on_disabled_hover_text(tr("Select two databases")).clicked() {
                    acts.push(Act::Compare);
                }
                if ui.add(theme::btn(tr("📤  Export…"))).clicked() {
                    acts.push(Act::Export);
                }
                if ui.add_enabled(!sel.is_empty(), theme::btn("🔑  Password…")).clicked() {
                    acts.push(Act::SetPw(sel.clone()));
                }
                if ui.add_enabled(!sel.is_empty(), theme::btn(tr("🚫  Exclude"))).clicked() {
                    acts.push(Act::Exclude(sel.clone(), true));
                }
                if ui.add_enabled(!sel.is_empty(), theme::danger_outline(p, tr("🗑  Trash"))).clicked() {
                    acts.push(Act::Trash(sel.clone()));
                }
            }
            if !sel.is_empty() {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.add(egui::Button::new(RichText::new(tr("Deselect")).color(p.accent)).frame(false)).clicked() {
                        self.sel.clear();
                    }
                    ui.label(RichText::new(plural(sel.len(), "selected item", "selected items")).color(p.muted));
                });
            }
        });
        ui.add_space(12.0);

        let view = self.visible();
        theme::card(p).inner_margin(Margin::symmetric(8, 6)).show(ui, |ui| {
            ui.set_min_size(ui.available_size());
            if view.is_empty() {
                if self.rows.is_empty() && (self.scanning || self.refreshing) {
                    theme::empty_state(ui, p, "🔍", tr("Looking for databases…"), tr("Spotlight, OneDrive, cloud and external volumes."));
                } else {
                    theme::empty_state(ui, p, "📂", tr("No database here"), tr("Change the filter or the search, or add a .kdbx file."));
                }
                return;
            }
            self.table(ui, p, manage, &view, acts);
        });
    }

    pub(super) fn table(&mut self, ui: &mut egui::Ui, p: Pal, manage: bool, view: &[usize], acts: &mut Vec<Act>) {
        let all_sel = view.iter().all(|&i| self.sel.contains(&self.rows[i].path));
        let mut toggle_all = None;
        let mut clicked: Option<(String, bool)> = None;
        let mut checked: Vec<(String, bool)> = Vec::new();
        let rows = &self.rows;
        let sel = &self.sel;
        let assign = &self.assign;
        let nodes = &self.nodes;
        let head = |ui: &mut egui::Ui, t: &str| {
            ui.label(RichText::new(t.to_uppercase()).size(11.0).strong().color(p.muted));
        };
        let mut tb = TableBuilder::new(ui)
            .striped(false)
            .resizable(true)
            .auto_shrink([false, false])
            .sense(egui::Sense::click())
            .cell_layout(egui::Layout::left_to_right(egui::Align::Center))
            .column(Column::exact(28.0))
            .column(Column::initial(240.0).at_least(120.0).clip(true))
            .column(Column::initial(150.0).at_least(60.0).clip(true))
            .column(Column::initial(240.0).at_least(80.0).clip(true))
            .column(Column::initial(120.0))
            .column(Column::exact(44.0))
            .column(Column::initial(118.0));
        if manage {
            tb = tb.column(Column::initial(76.0)).column(Column::remainder().clip(true));
        } else {
            tb = tb.column(Column::remainder());
        }
        tb.header(30.0, |mut h| {
            h.col(|ui| {
                let mut a = all_sel;
                if ui.checkbox(&mut a, "").on_hover_text(tr("Select all the visible ones")).changed() {
                    toggle_all = Some(a);
                }
            });
            for t in [tr("Name"), "Wallet", tr("Folder"), tr("Location"), "Pw", tr("Modified")] {
                h.col(|ui| head(ui, t));
            }
            if manage {
                h.col(|ui| head(ui, tr("Size")));
                h.col(|ui| head(ui, tr("To review")));
            } else {
                h.col(|_| {});
            }
        })
        .body(|body| {
            body.rows(38.0, view.len(), |mut row| {
                let r = &rows[view[row.index()]];
                let is_sel = sel.contains(&r.path);
                row.set_selected(is_sel);
                // old or backup files: tinted row and name in the "aged" color
                let aged = r.flags.iter().find(|f| matches!(f, Flag::Old | Flag::Backup)).copied();
                let tint = |ui: &mut egui::Ui| {
                    if aged.is_some() {
                        ui.painter().rect_filled(ui.max_rect().expand2(egui::vec2(4.0, 0.0)), 0.0, theme::soft(p.aged, 26));
                    }
                };
                row.col(|ui| {
                    tint(ui);
                    let mut c = is_sel;
                    if ui.checkbox(&mut c, "").changed() {
                        checked.push((r.path.clone(), c));
                    }
                });
                row.col(|ui| {
                    tint(ui);
                    if let Some(f) = aged {
                        let tag = if f == Flag::Old { "OLD" } else { "BACKUP" };
                        theme::pill(ui, tag, p.aged).on_hover_text(tr("Old or backup file: it is usually not the one to use"));
                        ui.add(egui::Label::new(RichText::new(r.display()).strong().color(p.aged)).truncate()).on_hover_text(&r.name);
                    } else {
                        ui.add(egui::Label::new(RichText::new(r.display()).strong()).truncate()).on_hover_text(&r.name);
                    }
                    if !r.alias.is_empty() {
                        ui.add(egui::Label::new(RichText::new(&r.short).size(11.5).color(p.muted)).truncate());
                    }
                });
                row.col(|ui| {
                    tint(ui);
                    match assign.get(&r.path) {
                        Some(n) => {
                            ui.add(egui::Label::new(RichText::new(n.replace('/', " › ")).color(p.teal)).truncate()).on_hover_text(n);
                        }
                        None => {
                            ui.label(RichText::new("—").color(p.muted));
                        }
                    }
                });
                row.col(|ui| {
                    tint(ui);
                    ui.add(egui::Label::new(RichText::new(&r.pretty).color(p.muted)).truncate()).on_hover_text(&r.path);
                });
                row.col(|ui| {
                    tint(ui);
                    theme::pill(ui, trs(&r.loc), loc_color(p, &r.loc));
                });
                row.col(|ui| {
                    tint(ui);
                    if r.pw {
                        theme::pill(ui, "🔑", p.ok).on_hover_text(tr("Password saved in the vault"));
                    } else {
                        ui.label(RichText::new("—").color(p.muted));
                    }
                });
                row.col(|ui| {
                    tint(ui);
                    ui.label(RichText::new(fmt_time(r.mtime)).size(12.5).color(p.muted));
                });
                if manage {
                    row.col(|ui| {
                    tint(ui);
                        ui.label(RichText::new(fmt_size(r.size)).size(12.5).color(p.muted));
                    });
                    row.col(|ui| {
                    tint(ui);
                        for f in &r.flags {
                            let resp = theme::pill(ui, f.label(), flag_color(p, *f));
                            if *f == Flag::Ident {
                                let tip: Vec<String> = r.twins.iter().map(|(n, d)| format!("{n}  ({d})")).collect();
                                resp.on_hover_text(tf!("Same content as:\n{}", tip.join("\n")));
                            }
                        }
                    });
                } else {
                    row.col(|ui| tint(ui));
                }
                let resp = row.response();
                if resp.clicked() {
                    clicked = Some((r.path.clone(), ui_mod(&resp)));
                }
                if resp.double_clicked() {
                    acts.push(Act::Open(vec![r.path.clone()]));
                }
                resp.context_menu(|ui| {
                    let targets: Vec<String> =
                        if is_sel { rows.iter().filter(|x| sel.contains(&x.path)).map(|x| x.path.clone()).collect() } else { vec![r.path.clone()] };
                    let one = targets.len() == 1;
                    let mut item = |ui: &mut egui::Ui, t: &str, a: Act| {
                        if ui.button(t).clicked() {
                            acts.push(a);
                            ui.close_menu();
                        }
                    };
                    item(ui, tr("▶  Open in KeePassXC"), Act::Open(targets.clone()));
                    item(ui, tr("🔑  Set or change password…"), Act::SetPw(targets.clone()));
                    if one && r.pw {
                        item(ui, tr("👁  Show password…"), Act::Show(r.path.clone()));
                        item(ui, tr("📋  Copy password"), Act::Copy(r.path.clone()));
                    }
                    item(ui, tr("✖  Remove password from the vault"), Act::Forget(targets.clone()));
                    ui.separator();
                    if one {
                        item(ui, tr("📁  Show in Finder"), Act::Reveal(r.path.clone()));
                        item(ui, tr("🏷  Short name…"), Act::Alias(r.path.clone()));
                        item(ui, tr("✏  Rename the file…"), Act::Rename(r.path.clone()));
                        ui.separator();
                    }
                    item(ui, tr("🚫  Exclude from the list"), Act::Exclude(targets.clone(), true));
                    if one {
                        item(ui, tr("🚫  Exclude the whole folder"), Act::ExcludeDir(r.path.clone()));
                    }
                    item(ui, tr("🗑  Move to Trash…"), Act::Trash(targets.clone()));
                    ui.separator();
                    ui.menu_button(tr("🏢  Assign to wallet"), |ui| client_menu_items(ui, nodes, &targets, acts));
                });
            });
        });
        if let Some(a) = toggle_all {
            for &i in view {
                let p = self.rows[i].path.clone();
                if a {
                    self.sel.insert(p);
                } else {
                    self.sel.remove(&p);
                }
            }
        }
        for (p, c) in checked {
            if c {
                self.sel.insert(p);
            } else {
                self.sel.remove(&p);
            }
        }
        if let Some((p, multi)) = clicked {
            if multi {
                if !self.sel.remove(&p) {
                    self.sel.insert(p);
                }
            } else {
                self.sel.clear();
                self.sel.insert(p);
            }
        }
    }

    pub(super) fn excluded_page(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, p: Pal) {
        theme::page_header(ui, p, tr("Excluded"), tr("Databases and folders hidden from the list. They are not touched on disk."));
        ui.add_space(16.0);
        let dirs = self.excl_dirs.clone();
        let mut restore_dir = None;
        let mut restore = Vec::new();
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            theme::section(ui, p, tr("Excluded folders"));
            theme::card(p).inner_margin(Margin::same(8)).show(ui, |ui| {
                ui.set_width(ui.available_width());
                if dirs.is_empty() {
                    ui.label(RichText::new(tr("No excluded folder.")).color(p.muted));
                }
                for (i, d) in dirs.iter().enumerate() {
                    if i > 0 {
                        ui.separator();
                    }
                    let n = self.rows.iter().filter(|r| &r.excl_dir == d).count();
                    if theme::list_row(ui, p, "📁", &pretty_dir(d), &plural(n, "database", "databases"), tr("Restore")) {
                        restore_dir = Some(d.clone());
                    }
                }
            });
            ui.add_space(16.0);
            theme::section(ui, p, tr("Excluded databases"));
            theme::card(p).inner_margin(Margin::same(8)).show(ui, |ui| {
                ui.set_width(ui.available_width());
                let ex: Vec<&Row> = self.rows.iter().filter(|r| r.excl_file).collect();
                if ex.is_empty() {
                    ui.label(RichText::new(tr("No excluded database.")).color(p.muted));
                }
                for (i, r) in ex.iter().enumerate() {
                    if i > 0 {
                        ui.separator();
                    }
                    if theme::list_row(ui, p, "🗄", r.display(), &r.pretty, tr("Restore")) {
                        restore.push(r.path.clone());
                    }
                }
            });
        });
        if let Some(d) = restore_dir {
            ops::set_dir_excluded(&d, false);
            self.refresh(ctx);
        }
        if !restore.is_empty() {
            ops::set_excluded(&restore, false);
            self.refresh(ctx);
        }
    }

    pub(super) fn trash_page(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, p: Pal) {
        theme::page_header(ui, p, tr("Trash"), tr("Databases moved to the Trash by this app. You can put them back where they were."));
        ui.add_space(16.0);
        let items = self.trash.clone();
        let mut restore = Vec::new();
        theme::card(p).inner_margin(Margin::same(8)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            if items.is_empty() {
                theme::empty_state(ui, p, "🗑", tr("The Trash is empty"), tr("The databases you move to the Trash appear here."));
                return;
            }
            egui::ScrollArea::vertical().auto_shrink([false, true]).show(ui, |ui| {
                for (i, t) in items.iter().enumerate() {
                    if i > 0 {
                        ui.separator();
                    }
                    if theme::list_row(ui, p, "🗄", &t.name, &format!("{}  ·  {}", t.pretty, fmt_time(t.when)), tr("↶  Restore")) {
                        restore.push(t.tid.clone());
                    }
                }
            });
        });
        if !restore.is_empty() {
            let (k, errs) = ops::restore(&restore);
            let m = tf!("Restored: {}.", k);
            if errs.is_empty() {
                self.say(m)
            } else {
                self.fail(format!("{m} {}", errs.join(" ")))
            }
            self.refresh(ctx);
        }
    }

    pub(super) fn vault_page(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, p: Pal) {
        theme::page_header(ui, p, "Vault", tr("The database passwords are kept in a KeePass database (KDBX 4) on this Mac. No Keychain."));
        ui.add_space(16.0);
        let (unlocked, n) = {
            let v = self.vault.lock().unwrap();
            (v.is_unlocked(), v.count())
        };
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            theme::card(p).inner_margin(Margin::same(20)).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    let (icon, col) = if unlocked { ("🔓", p.ok) } else { ("🔒", p.warn) };
                    Frame::NONE.fill(theme::soft(col, 34)).corner_radius(CornerRadius::same(14)).inner_margin(Margin::same(12)).show(ui, |ui| {
                        ui.label(RichText::new(icon).size(26.0).color(col));
                    });
                    ui.add_space(6.0);
                    ui.vertical(|ui| {
                        ui.label(RichText::new(if unlocked { tr("Unlocked") } else { tr("Locked") }).size(20.0).strong().color(col));
                        ui.label(
                            RichText::new(if unlocked {
                                tf!("{} in the vault", plural(n, "saved password", "saved passwords"))
                            } else {
                                tr("Unlock with the master password to use the saved passwords.").into()
                            })
                            .color(p.muted),
                        );
                    });
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if unlocked {
                            if ui.add(theme::btn(tr("🔑  Change master password…"))).clicked() {
                                self.authed(Then::ChangeMaster);
                            }
                            if ui.add(theme::btn(tr("🔒  Lock now"))).clicked() {
                                self.lock_now(ctx);
                            }
                        } else if ui.add(theme::primary(p, tr("🔓  Unlock…"))).clicked() {
                            self.open_vault_modal();
                        }
                    });
                });
            });
            ui.add_space(16.0);
            theme::section(ui, p, tr("Protection"));
            theme::card(p).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal_wrapped(|ui| {
                    theme::pill(ui, "KDBX 4", p.accent);
                    theme::pill(ui, "AES-256 · Argon2id 64 MiB", p.accent);
                    theme::pill(ui, tr("Locks after 15 min"), p.teal);
                    theme::pill(ui, tr("Locks on sleep / screen lock"), p.teal);
                    theme::pill(ui, tr("Re-confirm every 5 min"), p.teal);
                    theme::pill(ui, tr("Clipboard cleared after 30 s"), p.teal);
                });
                ui.add_space(8.0);
                ui.label(RichText::new(tr("Showing, copying and exporting passwords asks for the master password again.")).color(p.muted));
                ui.label(
                    RichText::new(tr("You can open it with KeePassXC too (same master password): \"Database\" group, one entry per file, \"Percorso\" (path) field with the full path."))
                        .color(p.muted),
                );
                ui.horizontal(|ui| {
                    ui.label(RichText::new("File:").color(p.muted));
                    ui.label(RichText::new(pretty_dir(&config::file(VAULT).to_string_lossy())).monospace().size(12.0));
                });
                ui.horizontal(|ui| {
                    if ui.add(theme::btn(tr("📁  Show in Finder"))).clicked() {
                        let _ = std::process::Command::new("open").arg("-R").arg(config::file(VAULT)).spawn();
                    }
                    if ui.add(theme::btn(tr("🔐  Open in KeePassXC"))).on_hover_text(tr("It will ask for the master password")).clicked() {
                        let _ = std::process::Command::new("open").args(["-b", "org.keepassxc.keepassxc"]).arg(config::file(VAULT)).spawn();
                    }
                });
            });
            ui.add_space(16.0);
            self.backup_card(ui, ctx, p);
            ui.add_space(16.0);
            theme::section(ui, p, tr("Migration from the Keychain"));
            theme::card(p).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.label(tr("The previous version stored the passwords in the macOS Keychain. Import them into the vault: macOS may ask for permission for every item."));
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    if ui.add_enabled(unlocked, theme::primary(p, tr("📥  Import from the Keychain"))).on_disabled_hover_text(tr("Unlock the vault first")).clicked() {
                        self.authed(Then::Keychain);
                    }
                    if !self.migrated.is_empty()
                        && ui.add(theme::danger_outline(p, tf!("Remove the {} imported ones from the Keychain", self.migrated.len()))).clicked()
                    {
                        let k = self.migrated.iter().filter(|p| ops::keychain_delete(p)).count();
                        self.migrated.clear();
                        self.say(tf!("Removed from the Keychain: {}.", k));
                    }
                });
            });
        });
    }

    pub(super) fn backup_card(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, p: Pal) {
        theme::section(ui, p, tr("Vault backup"));
        theme::card(p).show(ui, |ui| {
            ui.set_width(ui.available_width());
            let mut changed = false;
            ui.horizontal(|ui| {
                ui.label(RichText::new(tr("Folder:")).color(p.muted));
                match &self.backup_cfg.dir {
                    Some(d) => ui.label(RichText::new(pretty_dir(d)).monospace().size(12.0)),
                    None => ui.label(RichText::new(tr("not set")).color(p.warn)),
                };
            });
            ui.horizontal(|ui| {
                if ui.add(theme::btn(tr("📁  Choose folder…"))).clicked() {
                    if let Some(d) = rfd::FileDialog::new().set_title("Vault backup folder").pick_folder() {
                        self.backup_cfg.dir = Some(d.to_string_lossy().into_owned());
                        changed = true;
                    }
                }
                if let Some(d) = self.backup_cfg.dir.clone() {
                    if ui.add(theme::btn(tr("Show in Finder"))).clicked() {
                        let _ = std::process::Command::new("open").arg(d).spawn();
                    }
                }
                if let Some(last) = self.backups.first().map(|b| b.path.clone()) {
                    if ui.add(theme::btn(tr("🔎  Check the latest"))).on_hover_text(tr("Restore test: extracts the backup and opens the vault with the master password")).clicked() {
                        self.spawn_verify(ctx, last, true);
                    }
                }
                let label = if self.backup_running { tr("Backup in progress…") } else { tr("💾  Back up now") };
                if ui.add_enabled(self.backup_cfg.dir.is_some() && !self.backup_running, theme::primary(p, label)).clicked() {
                    self.start_backup(ctx, "manual", true);
                }
            });
            ui.add_space(6.0);
            changed |= ui.checkbox(&mut self.backup_cfg.auto, tr("Automatic backup after every change to the vault or the wallets")).changed();
            ui.horizontal_wrapped(|ui| {
                ui.label(tr("Retention: keep the last"));
                changed |= ui.add(egui::DragValue::new(&mut self.backup_cfg.keep).range(1..=1000)).changed();
                ui.label(tr("backups and delete the ones older than"));
                changed |= ui.add(egui::DragValue::new(&mut self.backup_cfg.days).range(0..=3650)).changed();
                ui.label(tr("days (0 = never)."));
            });
            ui.label(
                RichText::new(tr("Every backup is a YYYY-MM-DD_hh-mm-ss folder with two files: backup.zip (encrypted vault.kdbx, wallets, names, exclusions) and database.zip (a copy of all the known databases, except the excluded ones), plus manifest.json. Retention is applied at the next backup; the most recent one is never deleted."))
                    .size(12.0)
                    .color(p.muted),
            );
            if changed {
                backup::save_settings(&self.backup_cfg);
                self.reload_backups();
            }
            if !self.backups.is_empty() {
                ui.add_space(8.0);
                ui.label(RichText::new(tf!("Backups available: {}", self.backups.len())).strong());
                let mut restore = None;
                for (i, b) in self.backups.iter().take(8).enumerate() {
                    if i > 0 {
                        ui.separator();
                    }
                    let chk = match &b.check {
                        Some(c) if c.ok => tf!("  ·  ✔ checked {}", fmt_time(c.when)),
                        Some(c) => tf!("  ·  ⚠ check failed: {}", c.detail),
                        None => tr("  ·  not checked").to_string(),
                    };
                    let sub = format!("{}  ·  {}{}{chk}", fmt_time(b.created), trs(&b.reason), if b.has_vault { "" } else { tr("  ·  no vault") });
                    if theme::list_row(ui, p, "🗂", &b.name, &sub, tr("Restore…")) {
                        restore = Some(b.clone());
                    }
                }
                if let Some(b) = restore {
                    self.modal = Modal::RestoreBackup(b);
                }
            }
        });
    }
}

fn ui_mod(resp: &egui::Response) -> bool {
    resp.ctx.input(|i| i.modifiers.command || i.modifiers.ctrl)
}
