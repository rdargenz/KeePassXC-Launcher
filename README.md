# KeePassXC Launcher

![KeePassXC Launcher: the Databases page with the Wallet tree in the sidebar](docs/screenshot.png)

A native macOS app (Rust + egui) that gathers your KeePass databases (`.kdbx`), keeps their passwords in an encrypted vault and opens them in KeePassXC already unlocked.

Made for people who work with many databases, for example one per customer: instead of remembering where each file is and which password it uses, you pick it from a list and open it.

## What it does

- **Finds your databases.** It searches for `.kdbx` files with Spotlight, in the cloud folders (`~/Library/CloudStorage`) and on external volumes.
- **Passwords in a vault.** The database passwords live in `vault.kdbx` (KDBX 4), never in the Keychain, in logs or in plain files.  
  Showing, copying and exporting a password asks for the master password again.
- **Unlocked opening.** A double click opens the database in KeePassXC without typing its password.
- **Wallets.** A tree of wallets and sub-wallets, assignment of databases and automatic folder → wallet rules.  
  Per-wallet Excel report, without passwords.
- **Search entries.** Search by title, user, URL or group across all databases with a saved password, with quick open from a global hotkey (⌥⌘K).
- **Copy and move entries** between databases, with attachments and history.  
  If the target already has the entry, it is duplicated.  
  You can choose the group of the target that receives the entries.  
  A safety copy is saved before writing and restored automatically on error.
- **Merge and compare** two databases: differences, missing entries, full merge with a preview.
- **Password health.** Reused, weak, empty, expired or expiring passwords, with a per-wallet summary.  
  Passwords are not kept: only a hash with a per-session salt and a strength estimate.
- **Tidy up.** Identical copies, old copies and sync conflicts.
- **Backup.** Every backup is a `YYYY-MM-DD_hh-mm-ss` folder with `backup.zip` (vault and app state), `database.zip` (a copy of every known database) and `manifest.json`.  
  Retention by count and by days, automatic backup after changes, automatic restore test and separate restore of the vault or of the databases.
- **Signed updates.** Releases are accepted only with a valid Ed25519 signature.
- **Themes**, light and dark.
- **English and Italian** interface (language menu, or follows macOS).

For a detailed description of every feature see the [user manual](docs/MANUAL.md).

## Requirements

- macOS
- [KeePassXC](https://keepassxc.org) (the app also uses `keepassxc-cli`, which ships with KeePassXC)
- [Rust](https://rustup.rs), only to build from source

## Installation

**From a release (no compiling).**  
Download `KeePassXC-Launcher.zip` from the [latest release](https://github.com/rdargenz/KeePassXC-Launcher/releases/latest), unzip it and move the app to `~/Applications`.  
The app is universal (Apple Silicon and Intel) and uses an ad hoc signature: on first launch use right click › Open, or run `xattr -dr com.apple.quarantine "KeePassXC Launcher.app"`.  
Alternatively clone the repository and run `bash install.sh`: it downloads the latest release and installs it.  
`install.sh` checks the download against the SHA-256 in `latest.json`, which protects from a corrupted download only; the Ed25519 signature is checked by the app when it updates itself.  
If you download `Install.command` with a browser, macOS blocks it the first time (right click › Open); cloning avoids this.

**From source.**

```bash
git clone https://github.com/rdargenz/KeePassXC-Launcher.git
cd KeePassXC-Launcher/launcher-rs
bash build-app.sh --no-publish    # tests, build and installation in ~/Applications
```

`build-app.sh` also accepts `--no-install` (build and publish only) and `--no-publish` (build and local installation).  
Publishing needs the signing key in `~/.config/keepassxc-launcher/release.key`, which is not part of the repository.

## First run

1. Open the app and create the vault with a master password.
2. The app looks for databases on your Mac.  
   For each one you can save its password in the vault.
3. Open a database with a double click: it opens in KeePassXC already unlocked.

## Data

Everything lives in `~/Library/Application Support/KeePassXC Launcher/`: the vault, the wallet tree, the exclusions, the settings and `launcher.log` (no passwords).  
State files are written atomically with `0600` permissions.  
Some state file names are in Italian (`clienti.json` holds the wallets, `nomi.json`…): they are kept as they are so data from earlier versions keeps working.

## Development

```bash
cd launcher-rs
cargo test --release -- --test-threads=1   # the tests change HOME: one at a time
cargo build --release && ./target/release/keepassxc-launcher --selftest
```

Tests against a real KeePassXC (run them with KeePassXC closed):

```bash
cargo test --release -- --ignored --test-threads=1 merge_e2e
```

Code layout: `src/app/` (interface), `vault.rs`, `kdb.rs` (database reading, read-only), `merge.rs` (merge and transfer through `keepassxc-cli`), `backup.rs`, `scan.rs`, `clients.rs` (wallets), `index.rs`, `update.rs`.  
Changes per version are in [`launcher-rs/CHANGELOG.md`](launcher-rs/CHANGELOG.md).

## Credits

Sidebar icons: [Noto Emoji](https://github.com/googlefonts/noto-emoji), © Google LLC, SIL Open Font License 1.1 (`launcher-rs/assets/icons`).

## Support

If the app is useful to you, you can support the project with a donation: [paypal.me/rdargenz](https://paypal.me/rdargenz).
