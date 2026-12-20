//! App state and flows: startup, list refresh, opening, export, actions.
use super::*;

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        config::ensure_sup();
        theme::install(&cc.egui_ctx);
        let (tx, rx) = channel();
        let modal = if Vault::exists() {
            Modal::Unlock { pw: String::new(), err: String::new() }
        } else {
            Modal::Create { p1: String::new(), p2: String::new(), err: String::new() }
        };
        let mut a = App {
            vault: Arc::new(Mutex::new(Vault::locked())),
            tx,
            rx,
            rows: vec![],
            sel: HashSet::new(),
            tab: Tab::Open,
            filter: Filter::All,
            search: String::new(),
            modal,
            status: (String::new(), false),
            undo_rename: None,
            migrated: vec![],
            scanning: false,
            refreshing: false,
            last_activity: Instant::now(),
            reauth_until: Instant::now(),
            hash_cache: Arc::new(Default::default()),
            skip_vault: false,
            focus_pending: true,
            pending_then: None,
            pending_auth: None,
            busy: false,
            excl_dirs: vec![],
            trash: vec![],
            pending_modal: None,
            pending_rename: None,
            pending_open: None,
            after_unlock: None,
            update: None,
            client_filter: None,
            pending_place: None,
            pending_open_one: None,
            pending_rules: false,
            expanded: load_expanded(),
            nodes: vec![],
            assign: Dict::new(),
            node_counts: HashMap::new(),
            nav_bottom_h: 300.0,
            index: None,
            health: None,
            indexing: false,
            entry_q: String::new(),
            entry_sel: HashSet::new(),
            old_days: 30,
            keep_choice: HashMap::new(),
            groups_on: HashSet::new(),
            old_sel: HashSet::new(),
            rules: clients::rules(),
            _hotkey: None,
            backup_cfg: backup::settings(),
            backups: vec![],
            backup_running: false,
            checking_update: false,
            updating: false,
            last_update_check: Instant::now(),
            pending_finish: None,
            merge_direct: false,
        };
        a.refresh(&cc.egui_ctx);
        a.scan(&cc.egui_ctx);
        a.check_update(&cc.egui_ctx, false);
        // lock the vault when the screen locks or the Mac sleeps
        {
            let c = cc.egui_ctx.clone();
            crate::syslock::spawn(a.vault.clone(), move || c.request_repaint());
        }
        // global hotkey ⌥⌘K: brings the app to the front with quick open
        if let Ok(m) = GlobalHotKeyManager::new() {
            if m.register(HotKey::new(Some(Modifiers::SUPER | Modifiers::ALT), Code::KeyK)).is_ok() {
                let (tx, c) = (Mutex::new(a.tx.clone()), cc.egui_ctx.clone());
                GlobalHotKeyEvent::set_event_handler(Some(move |e: GlobalHotKeyEvent| {
                    if e.state == HotKeyState::Pressed {
                        let _ = tx.lock().unwrap().send(Msg::Hotkey);
                        c.request_repaint();
                    }
                }));
                a._hotkey = Some(m);
            } else {
                config::log("hotkey ⌥⌘K not registered (already used by another app?)");
            }
        }
        a
    }

    pub(super) fn say(&mut self, m: impl Into<String>) {
        self.status = (m.into(), false);
    }

    pub(super) fn fail(&mut self, m: impl Into<String>) {
        self.status = (m.into(), true);
    }

    pub(super) fn unlocked(&self) -> bool {
        self.vault.lock().unwrap().is_unlocked()
    }

    pub(super) fn refresh(&mut self, ctx: &egui::Context) {
        self.refreshing = true;
        // read here, not on every frame
        self.excl_dirs = load_dict::<i64>(EXCL_D).into_keys().collect();
        self.trash = ops::trash_view();
        self.reload_clients();
        self.reload_backups();
        let (tx, v, c, cache) = (self.tx.clone(), self.vault.clone(), ctx.clone(), self.hash_cache.clone());
        std::thread::spawn(move || {
            let pwset: HashSet<String> = {
                let g = v.lock().unwrap();
                g.paths().into_iter().collect()
            };
            let rows = scan::collect(&|p| pwset.contains(p), &cache);
            let _ = tx.send(Msg::Rows(rows));
            c.request_repaint();
        });
    }

    pub(super) fn scan(&mut self, ctx: &egui::Context) {
        if self.scanning {
            return;
        }
        self.scanning = true;
        let (tx, c) = (self.tx.clone(), ctx.clone());
        std::thread::spawn(move || {
            let n = scan::scan_all(150);
            let _ = tx.send(Msg::Scanned(n));
            c.request_repaint();
        });
    }

    pub(super) fn row_by_path(&self, p: &str) -> Option<&Row> {
        self.rows.iter().find(|r| r.path == p)
    }

    pub(super) fn selected_paths(&self) -> Vec<String> {
        self.rows.iter().filter(|r| self.sel.contains(&r.path)).map(|r| r.path.clone()).collect()
    }

    pub(super) fn need_vault(&mut self) -> bool {
        if self.unlocked() {
            return true;
        }
        self.fail(tr("The vault is locked: unlock it with the master password."));
        self.modal = if Vault::exists() {
            Modal::Unlock { pw: String::new(), err: String::new() }
        } else {
            Modal::Create { p1: String::new(), p2: String::new(), err: String::new() }
        };
        false
    }

    /// Runs `then` right away if authentication is recent, otherwise asks for the master password.
    pub(super) fn authed(&mut self, then: Then) {
        if !self.need_vault() {
            return;
        }
        if Instant::now() < self.reauth_until {
            self.run_then(then);
        } else {
            self.modal = Modal::Reauth { pw: String::new(), err: String::new(), then };
        }
    }

    pub(super) fn run_then(&mut self, then: Then) {
        match then {
            Then::Show(p) => {
                let pw = self.vault.lock().unwrap().get(&p);
                match pw {
                    Some(pw) => {
                        self.modal = Modal::ShowPw { name: basename(&p), pw, until: Instant::now() + Duration::from_secs(30) }
                    }
                    None => self.fail(tr("There is no saved password for this database.")),
                }
            }
            Then::Copy(p) => {
                let pw = self.vault.lock().unwrap().get(&p);
                match pw {
                    Some(pw) => {
                        ops::copy_clip(&pw);
                        std::thread::spawn(move || {
                            std::thread::sleep(Duration::from_secs(30));
                            ops::clear_clip_if(&pw);
                        });
                        self.say(tr("Password copied. The clipboard is cleared in 30 seconds."));
                    }
                    None => self.fail(tr("There is no saved password for this database.")),
                }
            }
            Then::Export(xlsx, inc) => self.do_export(xlsx, inc),
            Then::Keychain => self.import_keychain(),
            Then::ChangeMaster => {
                self.modal = Modal::ChangeMaster { p1: String::new(), p2: String::new(), err: String::new() }
            }
        }
    }

    pub(super) fn do_export(&mut self, xlsx: bool, inc: bool) {
        let paths = if self.sel.is_empty() { self.rows.iter().filter(|r| !r.excluded()).map(|r| r.path.clone()).collect() } else { self.selected_paths() };
        let ext = if xlsx { "xlsx" } else { "csv" };
        let name = tf!("KeePass databases {}.{}", chrono::Local::now().format("%Y-%m-%d"), ext);
        let dl = home().join("Downloads");
        let Some(dest) = rfd::FileDialog::new().set_title("Save the list of databases with passwords").set_file_name(&name).set_directory(dl).add_filter(ext, &[ext]).save_file() else {
            return;
        };
        let mut d = dest.to_string_lossy().into_owned();
        if !d.to_lowercase().ends_with(&format!(".{ext}")) {
            d.push_str(&format!(".{ext}"));
        }
        if ops::in_cloud(&d) {
            self.modal = Modal::CloudExport { dest: d, xlsx, include_empty: inc };
        } else {
            self.finish_export(&d, xlsx, inc, paths);
        }
    }

    pub(super) fn finish_export(&mut self, dest: &str, xlsx: bool, inc: bool, paths: Vec<String>) {
        let (rows, k) = {
            let v = self.vault.lock().unwrap();
            ops::export_rows(&paths, &v, inc)
        };
        if rows.is_empty() {
            return self.fail(tr("None of the chosen databases has a saved password: there is nothing to export."));
        }
        match ops::write_export(dest, &rows, xlsx) {
            Ok(()) => {
                config::log(&format!("exported {} databases ({} with a password) to {}", rows.len(), k, basename(dest)));
                self.say(tf!("Exported {} to {}: {} with a password.", plural(rows.len(), "database", "databases"), basename(dest), k));
                let _ = std::process::Command::new("open").args(["-R", dest]).spawn();
            }
            Err(e) => self.fail(e),
        }
    }

    pub(super) fn import_keychain(&mut self) {
        let paths: Vec<String> = self.rows.iter().map(|r| r.path.clone()).collect();
        let (tx, v) = (self.tx.clone(), self.vault.clone());
        self.say(tr("Importing from the Keychain: macOS may ask for permission for every item."));
        std::thread::spawn(move || {
            let mut found = Vec::new();
            for p in paths {
                if v.lock().unwrap().has(&p) {
                    continue;
                }
                if let Some(pw) = ops::keychain_get(&p) {
                    found.push((p, pw));
                }
            }
            let done: Vec<String> = match vault::set_many(&v, &found) {
                Ok(()) => found.into_iter().map(|(p, _)| p).collect(),
                Err(e) => {
                    config::log(&format!("Keychain import not saved: {e}"));
                    vec![]
                }
            };
            let _ = tx.send(Msg::Migrated(done.len(), done));
        });
    }

    pub(super) fn open_selected(&mut self, ctx: &egui::Context, paths: Vec<String>, given: HashMap<String, String>, restart: bool, nounlock: bool, skip: Vec<String>) {
        let saved: HashMap<String, String> = {
            let v = self.vault.lock().unwrap();
            paths.iter().filter_map(|p| v.get(p).map(|s| (p.clone(), s))).collect()
        };
        let (tx, c) = (self.tx.clone(), ctx.clone());
        self.say(tr("Opening in KeePassXC…"));
        std::thread::spawn(move || {
            let r = ops::open_dbs(&paths, &given, &saved, restart, nounlock, &skip);
            let _ = tx.send(Msg::Open { r, paths, restart, given, skip });
            c.request_repaint();
        });
    }

    /// Opens the databases: if the vault is locked it asks to unlock it first; if the password of
    /// some database is missing it asks for it, checks it and (if chosen) stores it in the vault.
    pub(super) fn start_open(&mut self, ctx: &egui::Context, paths: Vec<String>) {
        if paths.is_empty() {
            return self.fail(tr("Select at least one database."));
        }
        if Vault::exists() && !self.unlocked() && !self.skip_vault {
            self.after_unlock = Some(paths);
            self.open_vault_modal();
            self.say(tr("Unlock the vault to open the databases with their saved passwords."));
            return;
        }
        if !self.unlocked() {
            return self.open_selected(ctx, paths, HashMap::new(), false, true, vec![]);
        }
        let missing: Vec<String> = {
            let v = self.vault.lock().unwrap();
            paths.iter().filter(|p| !v.has(p)).cloned().collect()
        };
        if missing.is_empty() {
            self.open_selected(ctx, paths, HashMap::new(), false, false, vec![]);
        } else {
            self.modal = Modal::OpenPw { all: paths, queue: missing, given: HashMap::new(), to_save: vec![], pw: String::new(), save: true, err: String::new() };
            self.focus_pending = true;
        }
    }

    pub(super) fn finish_open_pw(&mut self, ctx: &egui::Context, all: Vec<String>, given: HashMap<String, String>, to_save: Vec<(String, String)>) {
        if !to_save.is_empty() {
            let (tx, v, c, n) = (self.tx.clone(), self.vault.clone(), ctx.clone(), to_save.len());
            std::thread::spawn(move || {
                let m = match vault::set_many(&v, &to_save) {
                    Ok(()) => Msg::PwSaved { saved: n, failed: vec![], errors: vec![], unverified: false },
                    Err(e) => Msg::PwSaved { saved: 0, failed: vec![], errors: vec![e], unverified: false },
                };
                let _ = tx.send(m);
                c.request_repaint();
            });
        }
        // the "skipped" databases are not in given: KeePassXC will ask for their password
        let skip: Vec<String> = all.iter().filter(|p| !given.contains_key(*p) && !self.vault.lock().unwrap().has(p)).cloned().collect();
        self.open_selected(ctx, all, given, false, false, skip);
    }

    /// Runs `f` (Argon2id, slow) off the UI thread; the buttons stay disabled until it answers.
    pub(super) fn spawn_busy(&mut self, ctx: &egui::Context, f: impl FnOnce() -> Msg + Send + 'static) {
        self.busy = true;
        let (tx, c) = (self.tx.clone(), ctx.clone());
        std::thread::spawn(move || {
            let _ = tx.send(f());
            c.request_repaint();
        });
    }

    pub(super) fn recount(&mut self) {
        let mut c: HashMap<String, usize> = HashMap::new();
        for r in self.rows.iter().filter(|r| !r.excluded()) {
            if let Some(n) = self.assign.get(&r.path) {
                // counts the file in its node and in all ancestors
                let mut cur = Some(n.as_str());
                while let Some(x) = cur {
                    *c.entry(x.to_string()).or_default() += 1;
                    cur = parent_of(x);
                }
            }
        }
        self.node_counts = c;
    }

    pub(super) fn count_in(&self, node: &str) -> usize {
        self.node_counts.get(node).copied().unwrap_or(0)
    }

    pub(super) fn reload_clients(&mut self) {
        self.nodes = clients::nodes();
        self.assign = clients::assignments();
        self.recount();
        if let Some(ClientFilter::Node(n)) = &self.client_filter {
            if !self.nodes.contains(n) {
                self.client_filter = None;
            }
        }
    }

    pub(super) fn reload_backups(&mut self) {
        self.backups = match &self.backup_cfg.dir {
            Some(d) if !d.is_empty() => backup::list(d),
            _ => vec![],
        };
    }

    pub(super) fn tree_order(&self) -> Vec<String> {
        ordered(&self.nodes)
    }

    /// Is the node visible in the tree (all ancestors open)?
    pub(super) fn shown(&self, n: &str) -> bool {
        let mut cur = parent_of(n);
        while let Some(p) = cur {
            if !self.expanded.contains(p) {
                return false;
            }
            cur = parent_of(p);
        }
        true
    }

    pub(super) fn has_subnodes(&self, n: &str) -> bool {
        self.nodes.iter().any(|c| parent_of(c) == Some(n))
    }

    /// Files (not excluded) of the node, sub-nodes included.
    pub(super) fn files_in(&self, node: &str) -> Vec<String> {
        self.rows.iter().filter(|r| !r.excluded() && self.assign.get(&r.path).is_some_and(|x| clients::within(x, node))).map(|r| r.path.clone()).collect()
    }

    /// Realigns the KDBX vault groups with the wallet tree (only entries with a saved password).
    pub(super) fn place_in_vault(&mut self, ctx: &egui::Context, paths: Vec<String>) {
        backup::touch();
        if !self.unlocked() || paths.is_empty() {
            return;
        }
        let (tx, v, c) = (self.tx.clone(), self.vault.clone(), ctx.clone());
        std::thread::spawn(move || {
            let _ = tx.send(Msg::Placed(vault::place(&v, &paths)));
            c.request_repaint();
        });
    }

    pub(super) fn spawn_verify(&mut self, ctx: &egui::Context, path: std::path::PathBuf, manual: bool) {
        if !self.unlocked() {
            if manual {
                self.fail(tr("Unlock the vault to check the backup."));
            }
            return;
        }
        let (tx, v, c) = (self.tx.clone(), self.vault.clone(), ctx.clone());
        std::thread::spawn(move || {
            let r = backup::verify(&path, |f| vault::verify_file(&v, f));
            let _ = tx.send(Msg::Verified(r, manual));
            c.request_repaint();
        });
    }

    pub(super) fn start_backup(&mut self, ctx: &egui::Context, reason: &'static str, manual: bool) {
        if self.backup_running {
            return;
        }
        self.backup_running = true;
        let (tx, c) = (self.tx.clone(), ctx.clone());
        std::thread::spawn(move || {
            let _ = tx.send(Msg::BackupDone(backup::run(reason), manual));
            c.request_repaint();
        });
    }

    pub(super) fn check_update(&mut self, ctx: &egui::Context, manual: bool) {
        if self.checking_update {
            return;
        }
        self.checking_update = true;
        self.last_update_check = Instant::now();
        let (tx, c) = (self.tx.clone(), ctx.clone());
        std::thread::spawn(move || {
            let _ = tx.send(Msg::Update(update::check(), manual));
            c.request_repaint();
        });
    }

    pub(super) fn start_update(&mut self, ctx: &egui::Context) {
        let Some(r) = self.update.clone() else { return };
        self.updating = true;
        self.say(tf!("Downloading version {}…", r.version));
        let (tx, c) = (self.tx.clone(), ctx.clone());
        std::thread::spawn(move || {
            let _ = tx.send(Msg::UpdateReady(update::prepare(&r)));
            c.request_repaint();
        });
    }

    pub(super) fn spawn_remove(&mut self, ctx: &egui::Context, paths: Vec<String>) {
        let (tx, v, c) = (self.tx.clone(), self.vault.clone(), ctx.clone());
        std::thread::spawn(move || {
            let _ = tx.send(Msg::Removed(vault::remove_many(&v, &paths)));
            c.request_repaint();
        });
    }

    pub(super) fn start_rename(&mut self, ctx: &egui::Context, src: String, text: String, strict: bool, force: bool, undo: bool) {
        let (tx, v, c) = (self.tx.clone(), self.vault.clone(), ctx.clone());
        self.say(tr("Renaming…"));
        std::thread::spawn(move || {
            let r = ops::do_rename(&src, &text, strict, force, &v);
            let _ = tx.send(Msg::Renamed { r, src, text, undo });
            c.request_repaint();
        });
    }

    pub(super) fn start_compare(&mut self, ctx: &egui::Context, paths: Vec<String>, given: Vec<String>) {
        let (tx, v, c) = (self.tx.clone(), self.vault.clone(), ctx.clone());
        self.say(tr("Comparing…"));
        std::thread::spawn(move || {
            let r = (|| -> Result<CmpRes, String> {
                let mut pws = Vec::new();
                for (i, p) in paths.iter().enumerate() {
                    let pw = if !given[i].is_empty() { Some(given[i].clone()) } else { v.lock().unwrap().get(p) };
                    pws.push(pw);
                }
                if pws.iter().any(|p| p.is_none()) {
                    return Ok(CmpRes::Need(vec![false, false]));
                }
                let mut ents = Vec::new();
                let mut bad = vec![false; 2];
                for i in 0..2 {
                    match kdb::entries(&paths[i], pws[i].as_ref().unwrap()) {
                        Ok(e) => ents.push(e),
                        Err(kdb::OpenErr::BadKey) => {
                            bad[i] = true;
                            ents.push(vec![]);
                        }
                        Err(kdb::OpenErr::Other(e)) => return Err(tf!("Cannot read {}: {}", basename(&paths[i]), e)),
                    }
                }
                if bad.iter().any(|b| *b) {
                    return Ok(CmpRes::Need(bad));
                }
                let mt = |p: &str| std::fs::metadata(p).and_then(|m| m.modified()).ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map(|d| d.as_secs() as i64).unwrap_or(0);
                let b = ents.pop().unwrap();
                let a = ents.pop().unwrap();
                let pws: Vec<Zeroizing<String>> = pws.into_iter().map(|p| Zeroizing::new(p.unwrap_or_default())).collect();
                Ok(CmpRes::Done(Box::new(kdb::compare(&basename(&paths[0]), &basename(&paths[1]), (mt(&paths[0]), mt(&paths[1])), a, b)), pws))
            })();
            let _ = tx.send(Msg::Compare(r, paths));
            c.request_repaint();
        });
    }

    /// Opens the copy/move window for the selected entries.
    pub(super) fn open_transfer(&mut self, remove: bool) {
        let Some(ix) = self.index.clone() else { return };
        let items: Vec<(String, String, String)> = ix
            .items
            .iter()
            .filter(|it| self.entry_sel.contains(&(it.db.clone(), it.uuid.clone())))
            .map(|it| (it.db.clone(), it.uuid.clone(), format!("{} · {}", if it.title.is_empty() { tr("(untitled)") } else { &it.title }, basename(&it.db))))
            .collect();
        if items.is_empty() {
            return self.fail(tr("Select at least one entry."));
        }
        let cands: Vec<String> = {
            let v = self.vault.lock().unwrap();
            let mut c: Vec<String> = self.rows.iter().filter(|r| !r.excluded() && v.get(&r.path).is_some()).map(|r| r.path.clone()).collect();
            c.sort_by_key(|p| basename(p).to_lowercase());
            c
        };
        if cands.len() < 2 {
            return self.fail(tr("At least two databases with a password saved in the vault are needed."));
        }
        self.modal = Modal::Transfer { items, cands, dest: usize::MAX, remove, running: false, err: String::new(), groups: TransferGroups::default() };
    }

    pub(super) fn open_vault_modal(&mut self) {
        self.modal = if Vault::exists() {
            Modal::Unlock { pw: String::new(), err: String::new() }
        } else {
            Modal::Create { p1: String::new(), p2: String::new(), err: String::new() }
        };
        self.focus_pending = true;
    }

    pub(super) fn lock_now(&mut self, ctx: &egui::Context) {
        self.vault.lock().unwrap().lock();
        self.drop_index();
        self.reauth_until = Instant::now();
        self.say(tr("Vault locked."));
        self.refresh(ctx);
    }

    pub(super) fn apply(&mut self, ctx: &egui::Context, a: Act) {
        match a {
            Act::Open(paths) => self.start_open(ctx, paths),
            Act::Assign(paths, node) => {
                clients::assign(&paths, node.as_deref());
                self.reload_clients();
                self.say(match &node {
                    Some(n) => tf!("{} assigned to {}.", plural(paths.len(), "database", "databases"), n.replace('/', " › ")),
                    None => tf!("{} without a wallet.", plural(paths.len(), "database", "databases")),
                });
                self.place_in_vault(ctx, paths);
            }
            Act::NewClient(parent, assign) => {
                self.modal = Modal::ClientName { mode: ClientNameMode::New { parent, assign }, name: String::new(), err: String::new() };
                self.focus_pending = true;
            }
            Act::RenameClient(n) => {
                let name = clients::leaf(&n).to_string();
                self.modal = Modal::ClientName { mode: ClientNameMode::Rename(n), name, err: String::new() };
                self.focus_pending = true;
            }
            Act::DeleteClient(n) => self.modal = Modal::DeleteClient(n),
            Act::OpenClient(n) => {
                let files = self.files_in(&n);
                self.start_open(ctx, files);
            }
            Act::ToggleNode(n) => {
                if !self.expanded.remove(&n) {
                    self.expanded.insert(n);
                }
                save_expanded(&self.expanded);
            }
            Act::ExpandAll(open) => {
                self.expanded = if open { self.nodes.iter().cloned().collect() } else { HashSet::new() };
                save_expanded(&self.expanded);
            }
            Act::MergeInto(paths) => {
                self.merge_direct = true;
                self.start_compare(ctx, paths, vec![String::new(), String::new()]);
            }
            Act::CompareFiles(paths) => self.start_compare(ctx, paths, vec![String::new(), String::new()]),
            Act::NewRule(node) => {
                let folder = node.as_ref().and_then(|n| clients::common_folder(&self.files_in(n))).unwrap_or_default();
                let node = node.or_else(|| self.nodes.first().cloned()).unwrap_or_default();
                self.modal = Modal::Rule { folder, node, err: String::new() };
            }
            Act::DeleteRule(i) => {
                if i < self.rules.len() {
                    self.rules.remove(i);
                    clients::save_rules(&self.rules);
                    backup::touch();
                }
            }
            Act::ApplyRules => {
                let paths: Vec<String> = self.rows.iter().filter(|r| !r.excluded()).map(|r| r.path.clone()).collect();
                let done = clients::apply_rules(&paths);
                self.reload_clients();
                self.say(if done.is_empty() { tr("No file without a wallet matches the rules.").to_string() } else { tf!("Rules applied: {}.", plural(done.len(), "database assigned", "databases assigned")) });
                self.place_in_vault(ctx, done);
            }
            Act::Report => {
                let name = tf!("Wallet report {}.xlsx", chrono::Local::now().format("%Y-%m-%d"));
                if let Some(dest) = rfd::FileDialog::new().set_title("Save the per-wallet report").set_file_name(&name).set_directory(home().join("Downloads")).add_filter("xlsx", &["xlsx"]).save_file() {
                    let mut d = dest.to_string_lossy().into_owned();
                    if !d.to_lowercase().ends_with(".xlsx") {
                        d.push_str(".xlsx");
                    }
                    match report::write(&d, &self.rows, &self.assign, self.index.as_deref()) {
                        Ok(n) => {
                            let extra = if self.index.is_none() { tr(" (without entry statistics: unlock the vault to get them)") } else { "" };
                            self.say(tf!("Report saved: {} databases in {}{}.", n, basename(&d), extra));
                            let _ = std::process::Command::new("open").args(["-R", &d]).spawn();
                        }
                        Err(e) => self.fail(e),
                    }
                }
            }
            Act::FilterClient(f) => {
                if f.is_some() {
                    self.tab = Tab::Open;
                }
                self.client_filter = f;
            }
            Act::SetPw(paths) => {
                if self.need_vault() {
                    self.modal = Modal::SetPw { paths, pw: String::new(), verify: true };
                    self.focus_pending = true;
                }
            }
            Act::Show(p) => self.authed(Then::Show(p)),
            Act::Copy(p) => self.authed(Then::Copy(p)),
            Act::Forget(paths) => {
                if self.need_vault() {
                    self.spawn_remove(ctx, paths);
                }
            }
            Act::Reveal(p) => {
                let _ = std::process::Command::new("open").args(["-R", &p]).spawn();
            }
            Act::Alias(p) => {
                let t = self.row_by_path(&p).map(|r| r.alias.clone()).unwrap_or_default();
                self.modal = Modal::Alias { path: p, text: t };
                self.focus_pending = true;
            }
            Act::Rename(p) => {
                let t = basename(&p);
                self.modal = Modal::Rename { path: p, text: t };
                self.focus_pending = true;
            }
            Act::Exclude(paths, on) => {
                let n = ops::set_excluded(&paths, on);
                self.say(if on { tf!("Excluded {}.", plural(n, "database", "databases")) } else { tf!("Restored {}.", plural(n, "database", "databases")) });
                self.refresh(ctx);
            }
            Act::ExcludeDir(p) => {
                let d = dirname(&p);
                ops::set_dir_excluded(&d, true);
                self.say(tf!("Folder excluded: {}.", pretty_dir(&d)));
                self.refresh(ctx);
            }
            Act::Trash(paths) => self.modal = Modal::ConfirmTrash(paths),
            Act::Compare => {
                let p = self.selected_paths();
                if p.len() != 2 {
                    return self.fail(tr("Select exactly two databases."));
                }
                self.start_compare(ctx, p, vec![String::new(), String::new()]);
            }
            Act::SelEntry(db, uuid, on) => {
                if on {
                    self.entry_sel.insert((db, uuid));
                } else {
                    self.entry_sel.remove(&(db, uuid));
                }
            }
            Act::SelEntries(v, on) => {
                for k in v {
                    if on {
                        self.entry_sel.insert(k);
                    } else {
                        self.entry_sel.remove(&k);
                    }
                }
            }
            Act::Transfer(remove) => self.open_transfer(remove),
            Act::Export => {
                if self.need_vault() {
                    self.modal = Modal::ExportOpts { xlsx: true, include_empty: true };
                }
            }
        }
    }
}
