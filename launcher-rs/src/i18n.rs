//! Interface language: English (the source language) and Italian.
//! Every visible text is written once, in English, and looked up in the Italian table (`i18n_it.rs`) when the
//! language is Italian; a text without a translation is shown in English.
//!  - `tr("text")`: plain text.
//!  - `tf!("template {}", args…)`: text with values; `{}` is filled in order, the translation keeps the same order.
//!  - `trs(&str)`: for texts that are only known at run time (e.g. a stored reason).
//! The language is `Auto` (follows macOS), `English` or `Italiano`, saved in `language.json`.
use std::collections::HashMap;
use std::fmt::Display;
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::OnceLock;

include!("i18n_it.rs");

pub const SETTINGS: &str = "language.json";
static LANG: AtomicU8 = AtomicU8::new(0); // 0 = English, 1 = Italian
static CHOICE: AtomicU8 = AtomicU8::new(0); // 0 = Auto, 1 = English, 2 = Italian

#[derive(Clone, Copy, PartialEq, Debug)]
#[repr(u8)]
pub enum Choice {
    Auto = 0,
    English = 1,
    Italian = 2,
}

impl Choice {
    fn id(self) -> &'static str {
        match self {
            Choice::Auto => "auto",
            Choice::English => "en",
            Choice::Italian => "it",
        }
    }
}

/// The saved choice (Auto if none).
pub fn choice() -> Choice {
    let v: serde_json::Value = std::fs::read(crate::config::file(SETTINGS)).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
    match v.get("language").and_then(|x| x.as_str()) {
        Some("en") => Choice::English,
        Some("it") => Choice::Italian,
        _ => Choice::Auto,
    }
}

/// The choice in use (no disk access).
pub fn current() -> Choice {
    match CHOICE.load(Ordering::Relaxed) {
        1 => Choice::English,
        2 => Choice::Italian,
        _ => Choice::Auto,
    }
}

/// First language in the macOS preferences ("it-IT", "en-US"…).
fn system_italian() -> bool {
    let out = std::process::Command::new("defaults").args(["read", "-g", "AppleLanguages"]).output().ok();
    let text = out.map(|o| String::from_utf8_lossy(&o.stdout).into_owned()).unwrap_or_default();
    text.split('"').nth(1).is_some_and(|l| l.to_lowercase().starts_with("it"))
}

/// Applies a choice (and saves it when `save`).
pub fn apply(c: Choice, save: bool) {
    let it = match c {
        Choice::Italian => true,
        Choice::English => false,
        Choice::Auto => system_italian(),
    };
    LANG.store(it as u8, Ordering::SeqCst);
    CHOICE.store(c as u8, Ordering::SeqCst);
    if save {
        let _ = crate::config::write_private(&crate::config::file(SETTINGS), format!("{{\"language\": \"{}\"}}", c.id()).as_bytes());
    }
}

fn map() -> &'static HashMap<&'static str, &'static str> {
    static M: OnceLock<HashMap<&'static str, &'static str>> = OnceLock::new();
    M.get_or_init(|| IT.iter().copied().collect())
}

fn italian() -> bool {
    LANG.load(Ordering::Relaxed) == 1
}

/// Translated text (the same text if there is no translation or the language is English).
pub fn tr(s: &'static str) -> &'static str {
    if italian() {
        map().get(s).copied().unwrap_or(s)
    } else {
        s
    }
}

/// Like `tr`, for a text known only at run time.
pub fn trs(s: &str) -> String {
    if italian() {
        map().get(s).map(|t| t.to_string()).unwrap_or_else(|| s.to_string())
    } else {
        s.to_string()
    }
}

/// Fills the `{}` of the (translated) template with the arguments, in order.
pub fn tf(template: &'static str, args: &[&dyn Display]) -> String {
    let t = tr(template);
    let mut out = String::with_capacity(t.len() + 16);
    let mut it = args.iter();
    let mut rest = t;
    while let Some(i) = rest.find("{}") {
        out.push_str(&rest[..i]);
        if let Some(a) = it.next() {
            out.push_str(&a.to_string());
        }
        rest = &rest[i + 2..];
    }
    out.push_str(rest);
    out
}

#[macro_export]
macro_rules! tf {
    ($t:literal $(, $a:expr)* $(,)?) => {
        $crate::i18n::tf($t, &[$(&$a as &dyn ::std::fmt::Display),*])
    };
}

#[cfg(test)]
mod tests {
    use super::*;
    /// Every text passed to `tr("…")` / `tf!("…")` in the sources has an Italian translation.
    #[test]
    fn every_text_is_translated() {
        let files = [
            include_str!("app/clients_ui.rs"),
            include_str!("app/entries.rs"),
            include_str!("app/mod.rs"),
            include_str!("app/modals.rs"),
            include_str!("app/pages.rs"),
            include_str!("app/poll.rs"),
            include_str!("app/sidebar.rs"),
            include_str!("app/state.rs"),
            include_str!("backup.rs"),
            include_str!("clients.rs"),
            include_str!("index.rs"),
            include_str!("kdb.rs"),
            include_str!("merge.rs"),
            include_str!("ops.rs"),
            include_str!("report.rs"),
            include_str!("scan.rs"),
            include_str!("theme.rs"),
            include_str!("update.rs"),
            include_str!("vault.rs"),
        ];
        let table: HashMap<&str, &str> = IT.iter().copied().collect();
        let mut missing = Vec::new();
        for src in files {
            for marker in ["tr(\"", "tf!(\""] {
                let mut from = 0;
                while let Some(i) = src[from..].find(marker) {
                    let at = from + i;
                    let start = at + marker.len();
                    // a whole word: "push_str(" is not "tr("
                    if at > 0 && (src.as_bytes()[at - 1].is_ascii_alphanumeric() || src.as_bytes()[at - 1] == b'_') {
                        from = start;
                        continue;
                    }
                    let mut end = start;
                    let b = src.as_bytes();
                    while end < b.len() && b[end] != b'"' {
                        end += if b[end] == b'\\' { 2 } else { 1 };
                    }
                    let raw = &src[start..end];
                    // the table keys are compiled literals: compare after unescaping the common sequences
                    let key = raw.replace("\\n", "\n").replace("\\\"", "\"").replace("\\\\", "\\");
                    if !table.contains_key(key.as_str()) && !raw.is_empty() {
                        missing.push(raw.to_string());
                    }
                    from = end;
                }
            }
        }
        assert!(missing.is_empty(), "no Italian translation for: {missing:#?}");
    }

    #[test]
    fn templates_and_tables() {
        assert_eq!(tf("{} of {}", &[&1, &"x"]), "1 of x");
        // every translation keeps the same placeholders as its English text
        for (en, it) in IT {
            assert_eq!(en.matches("{}").count(), it.matches("{}").count(), "{en}");
        }
        LANG.store(1, Ordering::SeqCst);
        assert_eq!(tr("Cancel"), "Annulla");
        assert_eq!(tf("{} entries in {} databases · updated {}", &[&3, &2, &"ieri"]), "3 voci in 2 database · aggiornato ieri");
        assert_eq!(trs("nothing to translate here"), "nothing to translate here");
        LANG.store(0, Ordering::SeqCst);
        assert_eq!(tr("Cancel"), "Cancel");
    }
}
