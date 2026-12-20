//! Sidebar and status bar.
use super::*;

impl App {
    pub(super) fn sidebar(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, p: Pal) {
        ui.spacing_mut().item_spacing.y = 2.0; // tighter menu items
        theme::drag_strip(ui, 34.0); // room for the macOS window buttons
        ui.horizontal(|ui| {
            crate::icons::show(ui, "app", 38.0);
            ui.add_space(4.0);
            ui.vertical(|ui| {
                ui.add_space(1.0);
                ui.label(RichText::new("KeePassXC").size(15.0).strong());
                ui.label(RichText::new(format!("Launcher · v{}", update::VERSION)).size(12.0).color(p.muted));
            });
        });
        ui.add_space(20.0);
        theme::section(ui, p, "Database");
        let active = self.rows.iter().filter(|r| !r.excluded()).count();
        let review = self.rows.iter().filter(|r| !r.excluded() && !r.flags.is_empty()).count();
        let excl = self.rows.iter().filter(|r| r.excluded()).count();
        for (t, icon, label, badge) in [
            (Tab::Open, "📂", tr("Open"), Some(active)),
            (Tab::Manage, "✨", tr("Cleanup and management"), Some(review)),
            (Tab::Excluded, "🚫", tr("Excluded"), Some(excl)),
            (Tab::Trash, "🗑", tr("Trash"), Some(self.trash.len())),
            (Tab::Search, "🔍", tr("Search entries"), None),
            (Tab::Tidy, "🧹", tr("Tidy up"), Some(self.cleanup_issues())),
        ] {
            if theme::nav_item(ui, p, icon, label, self.tab == t, badge).clicked() {
                self.tab = t;
            }
        }
        ui.add_space(14.0);
        theme::section(ui, p, "Wallet");
        if theme::nav_item(ui, p, "🏢", tr("Manage wallet"), self.tab == Tab::Clients, Some(self.nodes.iter().filter(|n| !n.contains('/')).count())).clicked() {
            self.tab = Tab::Clients;
        }
        let order = self.tree_order();
        let mut pick = None;
        let mut toggle: Option<String> = None;
        // the tree uses all the space down to the block at the bottom (Security, vault, updates, theme)
        let tree_h = (ui.available_height() - self.nav_bottom_h - 12.0).max(90.0);
        egui::ScrollArea::vertical().id_salt("nav_clienti").max_height(tree_h).auto_shrink([false, true]).show(ui, |ui| {
            for n in order.iter().filter(|n| self.shown(n)) {
                let count = self.count_in(n);
                let sel = self.tab == Tab::Open && self.client_filter == Some(ClientFilter::Node(n.clone()));
                let chev = self.has_subnodes(n).then(|| self.expanded.contains(n));
                let (r, toggled) = theme::tree_item(ui, p, clients::leaf(n), clients::depth(n), sel, count, chev);
                if toggled {
                    toggle = Some(n.clone());
                } else if r.clicked() {
                    pick = Some(n.clone());
                }
            }
            let un = self.rows.iter().filter(|r| !r.excluded() && !self.assign.contains_key(&r.path) && !is_old_file(r)).count();
            let sel = self.tab == Tab::Open && self.client_filter == Some(ClientFilter::Unassigned);
            if theme::tree_item(ui, p, tr("No wallet"), 0, sel, un, None).0.clicked() {
                self.client_filter = Some(ClientFilter::Unassigned);
                self.tab = Tab::Open;
            }
        });
        if let Some(n) = pick {
            self.client_filter = Some(ClientFilter::Node(n));
            self.tab = Tab::Open;
        }
        if let Some(n) = toggle {
            if !self.expanded.remove(&n) {
                self.expanded.insert(n);
            }
            save_expanded(&self.expanded);
        }

        ui.with_layout(egui::Layout::bottom_up(egui::Align::Min), |ui| {
            // theme
            let name = if theme::choice().is_none() { tr("Auto").to_string() } else { tr(theme::active(ctx).name).to_string() };
            ui.menu_button(RichText::new(tf!("🎨  Theme: {}", name)).color(p.muted).size(12.5), |ui| theme::preset_menu(ui, ctx))
                .response
                .on_hover_text(tr("Choose the app colors"));
            let lang = match i18n::current() {
                i18n::Choice::Auto => tr("Auto"),
                i18n::Choice::English => "English",
                i18n::Choice::Italian => "Italiano",
            };
            ui.menu_button(RichText::new(tf!("🌐  Language: {}", lang)).color(p.muted).size(12.5), |ui| {
                for (c, label) in [(i18n::Choice::Auto, tr("Auto")), (i18n::Choice::English, "English"), (i18n::Choice::Italian, "Italiano")] {
                    if ui.selectable_label(i18n::current() == c, label).clicked() {
                        i18n::apply(c, true);
                        ui.close_menu();
                    }
                }
            })
            .response
            .on_hover_text(tr("Choose the language"));
            ui.add_space(8.0);
            let w = ui.available_width();
            let busy = self.scanning || self.refreshing;
            let label = if busy { tr("Searching…") } else { tr("🔄  Refresh") };
            if ui
                .add_enabled(!busy, theme::btn(label).min_size(egui::vec2(w, 32.0)))
                .on_hover_text(tr("Full search, cleanup of references to missing files and orphan passwords"))
                .clicked()
            {
                let (tx, v, c) = (self.tx.clone(), self.vault.clone(), ctx.clone());
                self.refreshing = true;
                std::thread::spawn(move || {
                    let vp = v.lock().unwrap().paths();
                    let h = ops::heal(&vp);
                    let _ = tx.send(Msg::Orphans(h.removed, h.orphans));
                    c.request_repaint();
                });
            }
            ui.add_space(8.0);
            // updates
            if let Some(r) = self.update.clone() {
                Frame::NONE
                    .fill(theme::soft(p.accent, 30))
                    .stroke(egui::Stroke::new(1.0_f32, theme::soft(p.accent, 120)))
                    .corner_radius(CornerRadius::same(12))
                    .inner_margin(Margin::same(12))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.label(RichText::new(tf!("⬆  Version {} available", r.version)).strong().color(p.accent_text))
                            .on_hover_text(tf!("Running: {}  ·  published: {}", update::VERSION, r.date));
                        if !r.notes.is_empty() {
                            ui.label(RichText::new(&r.notes).size(11.5).color(p.muted));
                        }
                        ui.add_space(4.0);
                        let w = ui.available_width();
                        let label = if self.updating { tr("Updating…") } else { tr("Update and restart") };
                        if ui.add_enabled(!self.updating, theme::primary(p, label).min_size(egui::vec2(w, 28.0))).clicked() {
                            self.start_update(ctx);
                        }
                    });
            } else {
                let label = if self.checking_update { tr("Checking for updates…").to_string() } else { tr("Check for updates").to_string() };
                if ui
                    .add_enabled(!self.checking_update, egui::Button::new(RichText::new(label).size(12.0).color(p.muted)).frame(false))
                    .on_hover_text(tf!("Source: {}", update::source()))
                    .clicked()
                {
                    self.check_update(ctx, true);
                }
            }
            ui.add_space(6.0);
            // vault
            let (unlocked, n) = {
                let v = self.vault.lock().unwrap();
                (v.is_unlocked(), v.count())
            };
            theme::card(p).inner_margin(Margin::same(12)).show(ui, |ui| {
                ui.set_width(ui.available_width());
                let (icon, title, col) = if unlocked {
                    ("🔓", tr("Vault unlocked"), p.ok)
                } else if self.skip_vault {
                    ("🔒", tr("Vault not in use"), p.muted)
                } else {
                    ("🔒", tr("Vault locked"), p.warn)
                };
                ui.horizontal(|ui| {
                    crate::icons::show(ui, icon, 20.0);
                    ui.vertical(|ui| {
                        ui.label(RichText::new(title).strong().color(col));
                        ui.label(
                            RichText::new(if unlocked { plural(n, "saved password", "saved passwords") } else { tr("Master password required").into() })
                                .size(11.5)
                                .color(p.muted),
                        );
                    });
                });
                ui.add_space(6.0);
                let w = ui.available_width();
                if unlocked {
                    if ui.add(theme::btn(tr("Lock now")).min_size(egui::vec2(w, 28.0))).clicked() {
                        self.lock_now(ctx);
                    }
                } else if ui.add(theme::primary(p, tr("Unlock…")).min_size(egui::vec2(w, 28.0))).clicked() {
                    self.open_vault_modal();
                }
            });
            // Security at the bottom (in bottom_up items are added from the bottom: first the item, then the title)
            ui.add_space(6.0);
            if theme::nav_item(ui, p, "🔑", "Vault", self.tab == Tab::Vault, None).clicked() {
                self.tab = Tab::Vault;
            }
            let issues = self.health.as_ref().map(|h| h.reused.iter().map(Vec::len).sum::<usize>() + h.weak.len() + h.expired.len());
            if theme::nav_item(ui, p, "🛡", tr("Password health"), self.tab == Tab::Health, issues).clicked() {
                self.tab = Tab::Health;
            }
            theme::section(ui, p, tr("Security"));
            self.nav_bottom_h = ui.min_rect().height();
        });
    }

    pub(super) fn status_bar(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, p: Pal) {
        ui.horizontal(|ui| {
            let (m, bad) = self.status.clone();
            if !m.is_empty() {
                let c = if bad { p.danger } else { p.ok };
                ui.label(RichText::new("●").size(9.0).color(c));
                ui.add(egui::Label::new(RichText::new(m).color(if bad { p.danger } else { p.muted })).truncate());
            }
            if let Some((dst, old)) = self.undo_rename.clone() {
                if ui.add(egui::Button::new(RichText::new(tf!("↶ Undo rename ({})", old)).color(p.accent)).frame(false)).clicked() {
                    self.undo_rename = None;
                    self.start_rename(ctx, dst, old, false, true, true);
                }
            }
            if self.scanning || self.refreshing {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.label(RichText::new(tr("Looking for databases…")).color(p.muted).size(12.0));
                    ui.spinner();
                });
            }
        });
    }
}
