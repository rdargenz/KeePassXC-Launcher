# Changelog

## 1.2.0
- The vault now locks when the screen locks and when the Mac goes to sleep, as well as after 15 minutes of inactivity.
- Copy and move: choose the group of the target database that receives the entries (or its root), instead of recreating the source groups.
- Italian interface, with a language menu (Auto follows macOS, English, Italiano); texts without a translation stay in English.

## 1.1.0
- Tidy up › Possible conflicts: every older version has a "Merge into the most recent…" button that opens the merge window directly (preview of the changes, safety copy, automatic restore on error), without going through the comparison.

## 1.0.0
First public release.

- Finds the `.kdbx` databases on the Mac (Spotlight, cloud folders, external volumes) and opens them in KeePassXC already unlocked.
- Passwords are kept in an encrypted KDBX 4 vault: never in the Keychain, in logs or in plain files; showing, copying and exporting ask for the master password again.
- Wallets: a tree of wallets and sub-wallets, automatic folder → wallet rules, per-wallet Excel report.
- Search the entries of all databases, with a global quick-open hotkey (⌥⌘K).
- Copy and move entries between databases, with attachments and history, safety copies and automatic restore.
- Compare and merge two databases with KeePassXC, with a preview.
- Password health: reused, weak, empty, expired and expiring passwords.
- Tidy up: identical copies, old copies and sync conflicts.
- Backups: vault and app state in `backup.zip`, a copy of every known database in `database.zip`, retention, automatic restore test, separate restore of the vault or of the databases.
- Signed (Ed25519) updates from the GitHub releases; the app is a universal binary (Apple Silicon and Intel).
- Themes: Auto, Slate, Paper, Solarized, Night, Graphite, Nord, High contrast.
