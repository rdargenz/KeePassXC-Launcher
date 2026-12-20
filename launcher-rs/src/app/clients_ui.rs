//! Wallets page and assignment menu.
use super::*;

// ---------- wallets ----------
impl App {
    pub(super) fn client_menu(&self, ui: &mut egui::Ui, targets: &[String], acts: &mut Vec<Act>) {
        client_menu_items(ui, &self.nodes, targets, acts);
    }

    pub(super) fn clients_page(&mut self, ui: &mut egui::Ui, p: Pal, acts: &mut Vec<Act>) {
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                theme::page_header(ui, p, "Wallet", tr("Organize the databases by wallet. The tree is mirrored in the vault groups (Database › Wallet › …)."));
            });
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.add(theme::primary(p, tr("➕  New wallet"))).clicked() {
                    acts.push(Act::NewClient(None, vec![]));
                }
                if ui.add(theme::btn(tr("Collapse all"))).clicked() {
                    acts.push(Act::ExpandAll(false));
                }
                if ui.add(theme::btn(tr("Expand all"))).clicked() {
                    acts.push(Act::ExpandAll(true));
                }
                if ui.add(theme::btn("📊  Report…")).on_hover_text(tr("Excel per wallet: databases, status, entry health (no passwords)")).clicked() {
                    acts.push(Act::Report);
                }
            });
        });
        ui.add_space(16.0);
        let order = self.tree_order();
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            if order.is_empty() {
                theme::card(p).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    theme::empty_state(ui, p, "🏢", tr("No wallets"), tr("Create a wallet, then assign the databases with the \"Wallet\" button or by right-clicking."));
                });
            }
            for n in order.iter().filter(|n| !n.contains('/')) {
                theme::card(p).inner_margin(Margin::same(12)).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    self.client_node(ui, p, n, &order, acts);
                });
                ui.add_space(10.0);
            }
            ui.add_space(6.0);
            self.rules_card(ui, p, acts);
            ui.add_space(12.0);
            let un: Vec<&Row> = self.rows.iter().filter(|r| !r.excluded() && !self.assign.contains_key(&r.path) && !is_old_file(r)).collect();
            theme::section(ui, p, &tf!("No wallet ({})", un.len()));
            theme::card(p).inner_margin(Margin::same(12)).show(ui, |ui| {
                ui.set_width(ui.available_width());
                if un.is_empty() {
                    ui.label(RichText::new(tr("Every database has a wallet.")).color(p.muted));
                }
                for r in un {
                    self.file_row(ui, p, r, 0, acts);
                }
            });
        });
    }

    pub(super) fn client_node(&self, ui: &mut egui::Ui, p: Pal, node: &str, order: &[String], acts: &mut Vec<Act>) {
        let d = clients::depth(node);
        let total = self.count_in(node);
        let open = self.expanded.contains(node);
        let direct: Vec<&Row> = self.rows.iter().filter(|r| !r.excluded() && self.assign.get(&r.path).map(String::as_str) == Some(node)).collect();
        let kids: Vec<&String> = order.iter().filter(|c| parent_of(c) == Some(node)).collect();
        let has_content = !direct.is_empty() || !kids.is_empty();
        ui.horizontal(|ui| {
            ui.add_space(d as f32 * 22.0);
            if has_content {
                if theme::chevron(ui, p, open).clicked() {
                    acts.push(Act::ToggleNode(node.to_string()));
                }
            } else {
                ui.add_space(20.0);
            }
            ui.label(RichText::new(if d == 0 { "🏢" } else if open { "📂" } else { "📁" }).size(if d == 0 { 18.0 } else { 15.0 }));
            let name = ui.add(egui::Label::new(RichText::new(clients::leaf(node)).strong().size(if d == 0 { 16.0 } else { 14.0 })).sense(egui::Sense::click()));
            if has_content && name.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                acts.push(Act::ToggleNode(node.to_string()));
            }
            theme::pill(ui, plural(total, "database", "databases"), p.teal);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.add(theme::btn("🗑")).on_hover_text(tr("Delete")).clicked() {
                    acts.push(Act::DeleteClient(node.to_string()));
                }
                if ui.add(theme::btn("✏")).on_hover_text(tr("Rename")).clicked() {
                    acts.push(Act::RenameClient(node.to_string()));
                }
                if ui.add(theme::btn(tr("＋  Subfolder"))).clicked() {
                    acts.push(Act::NewClient(Some(node.to_string()), vec![]));
                }
                if ui.add(theme::btn("📐")).on_hover_text(tr("Automatic rule: assign the files in its folder to this wallet")).clicked() {
                    acts.push(Act::NewRule(Some(node.to_string())));
                }
                if ui.add(theme::btn(tr("Show"))).on_hover_text(tr("Filter the Databases list on this wallet")).clicked() {
                    acts.push(Act::FilterClient(Some(ClientFilter::Node(node.to_string()))));
                }
                if ui.add_enabled(total > 0, theme::primary(p, tr("▶  Open all"))).clicked() {
                    acts.push(Act::OpenClient(node.to_string()));
                }
            });
        });
        if !open {
            return;
        }
        for r in direct {
            self.file_row(ui, p, r, d + 1, acts);
        }
        for c in kids {
            ui.add_space(4.0);
            self.client_node(ui, p, c, order, acts);
        }
    }

    pub(super) fn file_row(&self, ui: &mut egui::Ui, p: Pal, r: &Row, indent: usize, acts: &mut Vec<Act>) {
        ui.horizontal(|ui| {
            ui.add_space(indent as f32 * 22.0 + 6.0);
            let aged = r.flags.iter().any(|f| matches!(f, Flag::Old | Flag::Backup));
            let name = RichText::new(r.display()).color(if aged { p.aged } else { p.text });
            if ui.add(egui::Label::new(name).sense(egui::Sense::click())).on_hover_text(tf!("{}\nDouble-click to open", r.path)).double_clicked() {
                acts.push(Act::Open(vec![r.path.clone()]));
            }
            if r.pw {
                theme::pill(ui, "🔑", p.ok).on_hover_text(tr("Password in the vault"));
            }
            ui.add(egui::Label::new(RichText::new(&r.pretty).size(11.5).color(p.muted)).truncate());
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.menu_button("🏢", |ui| client_menu_items(ui, &self.nodes, std::slice::from_ref(&r.path), acts)).response.on_hover_text(tr("Assign to wallet"));
                if ui.add(theme::btn("▶")).on_hover_text(tr("Open")).clicked() {
                    acts.push(Act::Open(vec![r.path.clone()]));
                }
            });
        });
    }

    pub(super) fn rules_card(&mut self, ui: &mut egui::Ui, p: Pal, acts: &mut Vec<Act>) {
        theme::section(ui, p, tr("Automatic rules"));
        theme::card(p).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(RichText::new(tr("Files found in a folder are assigned on their own to the chosen wallet (manual assignments stay).")).color(p.muted).size(12.0));
            ui.add_space(4.0);
            for (i, r) in self.rules.iter().enumerate() {
                ui.horizontal(|ui| {
                    ui.label("📁");
                    ui.add(egui::Label::new(pretty_dir(&r.folder)).truncate()).on_hover_text(&r.folder);
                    ui.label(RichText::new("→").color(p.muted));
                    theme::pill(ui, r.node.replace('/', " › "), p.teal);
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.add(theme::btn("🗑")).on_hover_text(tr("Delete the rule")).clicked() {
                            acts.push(Act::DeleteRule(i));
                        }
                    });
                });
            }
            ui.horizontal(|ui| {
                if ui.add(theme::btn(tr("➕  New rule…"))).clicked() {
                    acts.push(Act::NewRule(None));
                }
                if ui.add_enabled(!self.rules.is_empty(), theme::btn(tr("Apply now"))).clicked() {
                    acts.push(Act::ApplyRules);
                }
            });
        });
    }
}

/// Nodes in tree order: parent, then children in alphabetical order.
pub(super) fn ordered(nodes: &[String]) -> Vec<String> {
    fn walk(all: &[String], parent: Option<&str>, out: &mut Vec<String>) {
        let mut kids: Vec<&String> = all
            .iter()
            .filter(|n| match parent {
                None => !n.contains('/'),
                Some(p) => n.starts_with(&format!("{p}/")) && clients::depth(n) == clients::depth(p) + 1,
            })
            .collect();
        kids.sort_by_key(|n| clients::leaf(n).to_lowercase());
        for k in kids {
            out.push(k.clone());
            walk(all, Some(k), out);
        }
    }
    let mut out = Vec::new();
    walk(nodes, None, &mut out);
    out
}

/// Items of the "Assign to wallet" menu.
pub(super) fn client_menu_items(ui: &mut egui::Ui, nodes: &[String], targets: &[String], acts: &mut Vec<Act>) {
    for n in ordered(nodes) {
        let label = format!("{}{}", "      ".repeat(clients::depth(&n)), clients::leaf(&n));
        if ui.button(label).clicked() {
            acts.push(Act::Assign(targets.to_vec(), Some(n.clone())));
            ui.close_menu();
        }
    }
    if !nodes.is_empty() {
        ui.separator();
    }
    if ui.button(tr("No wallet")).clicked() {
        acts.push(Act::Assign(targets.to_vec(), None));
        ui.close_menu();
    }
    if ui.button(tr("➕  New wallet…")).clicked() {
        acts.push(Act::NewClient(None, targets.to_vec()));
        ui.close_menu();
    }
}
