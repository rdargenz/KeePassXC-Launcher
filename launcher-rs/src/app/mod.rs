//! Native interface (egui).
use crate::config::{self, *};
use crate::kdb;
use crate::ops::{self, OpenOutcome, RenameOutcome};
use crate::scan::{self, basename, dirname, pretty_dir, Flag, Row};
use crate::update;
use crate::merge;
use crate::{index, report};
use global_hotkey::hotkey::{Code, HotKey, Modifiers};
use global_hotkey::{GlobalHotKeyEvent, GlobalHotKeyManager, HotKeyState};
use zeroize::Zeroizing;
use crate::{backup, clients};
use crate::i18n::{self, tr, trs};
use crate::syslock;
use crate::vault::{self, Vault};
use crate::theme::{self, Pal};
use eframe::egui::{self, Color32, CornerRadius, Frame, Key, Margin, RichText};
use egui_extras::{Column, TableBuilder};
use std::collections::{HashMap, HashSet};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

mod clients_ui;
mod entries;
mod modals;
mod pages;
mod poll;
mod sidebar;
mod state;

use self::clients_ui::{client_menu_items, ordered};

const AUTO_LOCK: Duration = Duration::from_secs(15 * 60);
const REAUTH: Duration = Duration::from_secs(5 * 60);

#[derive(Clone, Copy, PartialEq)]
enum Tab {
    Open,
    Manage,
    Excluded,
    Trash,
    Clients,
    Vault,
    Search,
    Tidy,
    Health,
}

/// Wallet filter in the table.
#[derive(Clone, PartialEq)]
enum ClientFilter {
    Node(String),
    Unassigned,
}

enum ClientNameMode {
    New { parent: Option<String>, assign: Vec<String> },
    Rename(String),
}

#[derive(Clone, Copy, PartialEq)]
enum Filter {
    All,
    WithPw,
    WithoutPw,
    ToReview,
    Recent,
}

#[derive(Clone)]
enum Then {
    Show(String),
    Copy(String),
    Export(bool, bool),
    Keychain,
    ChangeMaster,
}

/// Destination-group picker of the copy/move window.
#[derive(Default)]
struct TransferGroups {
    /// target (index in `cands`) the list was loaded for; usize::MAX = none yet
    for_dest: Option<usize>,
    loading: bool,
    list: Vec<merge::GroupRef>,
    /// 0 = keep the original groups, 1 = the root, n+2 = `list[n]`
    pick: usize,
    err: String,
}
impl TransferGroups {
    /// Destination chain below the root: None = keep the original groups, Some(empty) = the root.
    fn dest(&self) -> Option<Vec<(String, String)>> {
        match self.pick {
            0 => None,
            1 => Some(Vec::new()),
            n => self.list.get(n - 2).map(|g| g.chain.clone()),
        }
    }
}

enum Modal {
    None,
    Create { p1: String, p2: String, err: String },
    Unlock { pw: String, err: String },
    Reauth { pw: String, err: String, then: Then },
    ChangeMaster { p1: String, p2: String, err: String },
    SetPw { paths: Vec<String>, pw: String, verify: bool },
    ShowPw { name: String, pw: String, until: Instant },
    Rename { path: String, text: String },
    Alias { path: String, text: String },
    ConfirmTrash(Vec<String>),
    Restart { paths: Vec<String>, given: HashMap<String, String>, skip: Vec<String> },
    Stale { paths: Vec<String>, stale: Vec<String>, restart: bool, given: HashMap<String, String> },
    /// Password for databases without a saved password, asked before opening them.
    OpenPw {
        all: Vec<String>,
        queue: Vec<String>,
        given: HashMap<String, String>,
        to_save: Vec<(String, String)>,
        pw: String,
        save: bool,
        err: String,
    },
    NeedsClose { path: String, text: String },
    ExportOpts { xlsx: bool, include_empty: bool },
    CloudExport { dest: String, xlsx: bool, include_empty: bool },
    ComparePw { paths: Vec<String>, pw: Vec<String>, bad: Vec<bool> },
    Compare { c: Box<kdb::Compare>, paths: Vec<String>, pws: Vec<Zeroizing<String>> },
    /// Merge: `target` = index of the database that receives the entries (0 = A, 1 = B).
    Merge {
        mode: merge::Mode,
        target: usize,
        c: Box<kdb::Compare>,
        paths: Vec<String>,
        pws: Vec<Zeroizing<String>>,
        changes: Option<Vec<String>>,
        running: bool,
        err: String,
    },
    Orphans(Vec<String>),
    /// Copies or moves the selected entries (`entry_sel`) to another database.
    Transfer { items: Vec<(String, String, String)>, cands: Vec<String>, dest: usize, remove: bool, running: bool, err: String, groups: TransferGroups },
    ClientName { mode: ClientNameMode, name: String, err: String },
    DeleteClient(String),
    RestoreBackup(backup::Info),
    /// Quick open (⌥⌘K anywhere, ⌘K in the app)
    Quick { q: String, sel: usize },
    Rule { folder: String, node: String, err: String },
}

enum Msg {
    Rows(Vec<Row>),
    Scanned(usize),
    VaultReady(Result<Vault, String>),
    Reauth(bool),
    MasterChanged(Result<(), String>),
    Removed(Result<usize, String>),
    Placed(Result<(), String>),
    Restored(Result<usize, String>),
    RestoredDb(Result<(usize, usize), String>),
    BackupDone(Result<Option<std::path::PathBuf>, String>, bool),
    Update(Result<Option<update::Release>, String>, bool),
    UpdateReady(Result<std::path::PathBuf, String>),
    Renamed { r: Result<RenameOutcome, String>, src: String, text: String, undo: bool },
    Open { r: Result<OpenOutcome, String>, paths: Vec<String>, restart: bool, given: HashMap<String, String>, skip: Vec<String> },
    OpenPwChecked { path: String, ok: Result<bool, String> },
    PwSaved { saved: usize, failed: Vec<String>, errors: Vec<String>, unverified: bool },
    Compare(Result<CmpRes, String>, Vec<String>),
    MergePreview(Result<Vec<String>, String>),
    Merged(Result<(String, std::path::PathBuf), String>),
    Transferred(Result<String, String>),
    TransferGroups(usize, Result<Vec<merge::GroupRef>, String>),
    KpxClosed(bool),
    Indexed(index::Index),
    Verified(Result<String, String>, bool),
    Hotkey,
    Orphans(usize, Vec<String>),
    Migrated(usize, Vec<String>),
}

enum CmpRes {
    Need(Vec<bool>),
    Done(Box<kdb::Compare>, Vec<Zeroizing<String>>),
}

pub struct App {
    vault: Arc<Mutex<Vault>>,
    tx: Sender<Msg>,
    rx: Receiver<Msg>,
    rows: Vec<Row>,
    sel: HashSet<String>,
    tab: Tab,
    filter: Filter,
    search: String,
    modal: Modal,
    status: (String, bool),
    undo_rename: Option<(String, String)>, // (new path, old name)
    migrated: Vec<String>,
    scanning: bool,
    refreshing: bool,
    last_activity: Instant,
    reauth_until: Instant,
    hash_cache: Arc<scan::HashCache>,
    skip_vault: bool,
    focus_pending: bool,
    pending_then: Option<Then>,
    pending_auth: Option<Then>,
    busy: bool,
    excl_dirs: Vec<String>,
    trash: Vec<TrashRec>,
    pending_modal: Option<Modal>,
    pending_rename: Option<(String, String, bool)>,
    pending_open: Option<(Vec<String>, HashMap<String, String>, bool, bool, Vec<String>)>,
    /// databases to open as soon as the vault is unlocked
    after_unlock: Option<Vec<String>>,
    update: Option<update::Release>,
    client_filter: Option<ClientFilter>,
    pending_place: Option<Vec<String>>,
    pending_open_one: Option<String>,
    pending_rules: bool,
    /// open wallet tree nodes (saved in albero.json)
    expanded: HashSet<String>,
    nodes: Vec<String>,
    assign: Dict<String>,
    /// databases (not excluded) per node, sub-nodes included: recomputed only when rows or wallets change
    node_counts: HashMap<String, usize>,
    /// height of the block at the bottom of the sidebar (previous frame): the rest goes to the wallet tree
    nav_bottom_h: f32,
    index: Option<Arc<index::Index>>,
    health: Option<Arc<index::Health>>,
    indexing: bool,
    entry_q: String,
    /// entries selected in the search: (database, UUID)
    entry_sel: HashSet<(String, String)>,
    old_days: u32,
    keep_choice: HashMap<String, String>,
    groups_on: HashSet<String>,
    old_sel: HashSet<String>,
    rules: Vec<clients::Rule>,
    /// keeps the global hotkey alive
    _hotkey: Option<GlobalHotKeyManager>,
    backup_cfg: backup::Settings,
    backups: Vec<backup::Info>,
    backup_running: bool,
    checking_update: bool,
    updating: bool,
    last_update_check: Instant,
    /// the next finished comparison opens the merge window directly (source = second path, target = first)
    merge_direct: bool,
    pending_finish: Option<(Vec<String>, HashMap<String, String>, Vec<(String, String)>)>,
}

fn fmt_time(ts: i64) -> String {
    if ts <= 0 {
        return String::new();
    }
    chrono::DateTime::from_timestamp(ts, 0)
        .map(|d| d.with_timezone(&chrono::Local).format("%d/%m/%Y %H:%M").to_string())
        .unwrap_or_default()
}

fn fmt_size(b: u64) -> String {
    if b < 1024 { format!("{b} B") } else if b < 1 << 20 { format!("{:.0} KB", b as f64 / 1024.0) } else { format!("{:.1} MB", b as f64 / 1048576.0) }
}

fn plural(n: usize, one: &str, many: &str) -> String {
    if n == 1 { format!("1 {}", trs(one)) } else { format!("{n} {}", trs(many)) }
}

enum Act {
    Open(Vec<String>),
    SetPw(Vec<String>),
    Show(String),
    Copy(String),
    Forget(Vec<String>),
    Reveal(String),
    Alias(String),
    Rename(String),
    Exclude(Vec<String>, bool),
    ExcludeDir(String),
    Trash(Vec<String>),
    Compare,
    Export,
    Assign(Vec<String>, Option<String>),
    NewClient(Option<String>, Vec<String>),
    RenameClient(String),
    DeleteClient(String),
    OpenClient(String),
    FilterClient(Option<ClientFilter>),
    ToggleNode(String),
    ExpandAll(bool),
    CompareFiles(Vec<String>),
    /// [target, source]: merge `source` into `target` (full KeePassXC merge, with preview)
    MergeInto(Vec<String>),
    SelEntry(String, String, bool),
    SelEntries(Vec<(String, String)>, bool),
    Transfer(bool),
    NewRule(Option<String>),
    DeleteRule(usize),
    ApplyRules,
    Report,
}

const TREE_STATE: &str = "albero.json";
fn load_expanded() -> HashSet<String> {
    std::fs::read(config::file(TREE_STATE)).ok().and_then(|b| serde_json::from_slice::<Vec<String>>(&b).ok()).unwrap_or_default().into_iter().collect()
}

fn save_expanded(s: &HashSet<String>) {
    let mut v: Vec<&String> = s.iter().collect();
    v.sort();
    if let Ok(b) = serde_json::to_vec_pretty(&v) {
        let _ = config::write_private(&config::file(TREE_STATE), &b);
    }
}

/// ".old.kdbx" files: old copies, they do not show up among the "No wallet" ones.
fn is_old_file(r: &Row) -> bool {
    r.name.to_lowercase().ends_with(".old.kdbx")
}

fn parent_of(n: &str) -> Option<&str> {
    n.rsplit_once('/').map(|x| x.0)
}

fn loc_color(p: Pal, loc: &str) -> Color32 {
    match loc {
        "Mac" => p.muted,
        "OneDrive" => p.blue,
        "Shared" => p.purple,
        "Cloud" | "iCloud" => p.teal,
        "Outlook attachment" => p.warn,
        _ => p.orange, // external volumes
    }
}

fn flag_color(p: Pal, f: Flag) -> Color32 {
    match f {
        Flag::Ident | Flag::WinPath => p.danger,
        Flag::Dup => p.purple,
        Flag::Old | Flag::Backup => p.aged,
        _ => p.warn,
    }
}

impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _f: &mut eframe::Frame) {
        self.poll(ctx);
        if ctx.input(|i| i.pointer.any_down() || !i.events.is_empty()) {
            self.last_activity = Instant::now();
        }
        {
            let mut v = self.vault.lock().unwrap();
            if v.is_unlocked() && self.last_activity.elapsed() > AUTO_LOCK {
                v.lock();
                drop(v);
                self.drop_index();
                self.say(tr("Vault locked after inactivity."));
                self.refresh(ctx);
            }
        }
        if syslock::take() {
            self.drop_index();
            self.reauth_until = Instant::now();
            self.say(tr("Vault locked: the screen was locked or the Mac went to sleep."));
            self.refresh(ctx);
        }
        ctx.request_repaint_after(Duration::from_secs(1));
        if self.last_update_check.elapsed() > Duration::from_secs(6 * 3600) {
            self.check_update(ctx, false);
        }
        // automatic backup: 30 s after the last change, if the folder is set
        if self.backup_cfg.auto && self.backup_cfg.dir.is_some() && !self.backup_running && backup::due(30) {
            self.start_backup(ctx, "automatic", false);
        }
        let p = theme::pal(ctx);
        let mut acts: Vec<Act> = Vec::new();
        if matches!(self.modal, Modal::None) && ctx.input(|i| i.modifiers.command && i.key_pressed(Key::K)) {
            self.modal = Modal::Quick { q: String::new(), sel: 0 };
            self.focus_pending = true;
        }

        egui::SidePanel::left("nav")
            .exact_width(252.0)
            .resizable(false)
            .show_separator_line(false)
            .frame(Frame::NONE.fill(p.panel).inner_margin(Margin { left: 14, right: 14, top: 0, bottom: 16 }))
            .show(ctx, |ui| self.sidebar(ui, ctx, p));

        egui::TopBottomPanel::bottom("status")
            .show_separator_line(false)
            .frame(Frame::NONE.fill(p.bg).inner_margin(Margin::symmetric(26, 8)))
            .show(ctx, |ui| self.status_bar(ui, ctx, p));

        egui::CentralPanel::default()
            .frame(Frame::NONE.fill(p.bg).inner_margin(Margin { left: 28, right: 28, top: 0, bottom: 6 }))
            .show(ctx, |ui| {
                theme::drag_strip(ui, 22.0);
                match self.tab {
                    Tab::Open | Tab::Manage => self.table_page(ui, ctx, p, &mut acts),
                    Tab::Excluded => self.excluded_page(ui, ctx, p),
                    Tab::Clients => self.clients_page(ui, p, &mut acts),
                    Tab::Search => self.search_page(ui, ctx, p, &mut acts),
                    Tab::Tidy => self.cleanup_page(ui, p, &mut acts),
                    Tab::Health => self.health_page(ui, ctx, p, &mut acts),
                    Tab::Trash => self.trash_page(ui, ctx, p),
                    Tab::Vault => self.vault_page(ui, ctx, p),
                }
            });

        for a in acts {
            self.apply(ctx, a);
        }
        self.modals(ctx);
    }
}
