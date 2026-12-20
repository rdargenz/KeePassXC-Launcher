# User manual — KeePassXC Launcher

This manual describes the features of the app one by one.
For an overview and the installation see the [README](../README.md).

## Contents

1. [First run and vault](#1-first-run-and-vault)
2. [Databases: list and opening](#2-databases-list-and-opening)
3. [Database passwords](#3-database-passwords)
4. [Wallets](#4-wallets)
5. [Search entries](#5-search-entries)
6. [Copy and move entries](#6-copy-and-move-entries)
7. [Compare and merge](#7-compare-and-merge)
8. [Password health](#8-password-health)
9. [Tidy up, excluded and trash](#9-tidy-up-excluded-and-trash)
10. [Backup and restore](#10-backup-and-restore)
11. [Updates and themes](#11-updates-and-themes)
12. [Security](#12-security)
13. [Troubleshooting](#13-troubleshooting)

The sidebar on the left holds the pages: **Open**, **Cleanup and management**, **Excluded**, **Trash**, **Search entries**, **Tidy up**, **Manage wallet** (the wallet tree), **Password health** and **Vault**.
At the bottom there are the vault status, the **Lock now** button, the update check and the theme choice.

---

## 1. First run and vault

The **vault** is a KeePass database (KDBX 4) that the app keeps on your Mac and that holds the passwords of all your other databases.
It is protected by a **master password**.

1. On first launch the app asks you to create the vault: choose the master password and confirm with **Create vault**.
2. Every time you open the app the vault is locked.  
   Unlock it with **Unlock…** (in the sidebar or on the **Vault** page).
3. The vault locks itself after 15 minutes of inactivity, when the screen locks and when the Mac goes to sleep.  
   **Lock now** closes it immediately.

**Do not forget the master password:** without it the passwords saved in the vault cannot be recovered.

On the **Vault** page you can:
- **Change master password…**
- **Show in Finder** the vault file;
- **Open in KeePassXC**: the vault is a normal KeePass database, with a `Database` group, one entry per file and the `Percorso` field (Italian for "path") holding the full path.

If you used the previous version, which stored the passwords in the macOS Keychain, the *Migration from the Keychain* section imports them into the vault with **Import from the Keychain**.
After the import you can remove them from the Keychain.

## 2. Databases: list and opening

The **Open** page lists the `.kdbx` databases found on the Mac.
The app looks for them with Spotlight, in the cloud folders (`~/Library/CloudStorage`) and on external volumes.

- **Filters:** *All*, *With password*, *Without password*, *To review* (files with flags) and *Recently used*.
- **Flags** next to the name: `old`, `backup`, `copy`, `duplicate name`, `Outlook` (mail attachment), `Windows path`, `identical` (same content as another file).
- **Opening:** **▶ Open in KeePassXC** for the selected rows, or **▶ Open all**.  
  **↺ Last selection** selects the ones opened last time.
- If the password is in the vault, KeePassXC opens with the database already unlocked.  
  If it is not, the app asks for it and you can store it in the vault.
- **✚ Add file…** adds by hand a database that the search does not find.
- Right click (or the row menu): **Set or change password…**, **Show password…**, **Copy password**, **Remove password from the vault**, **Show in Finder**, **Short name…**, **Rename the file…**, **Exclude from the list**, **Exclude the whole folder**, **Move to Trash…**, **Assign to wallet**.

If KeePassXC is already running, it has to be restarted to unlock the databases with their saved passwords: the app offers **Restart and open**.
If it has unsaved changes it may not quit.

## 3. Database passwords

- **🔑 Password…** saves or updates the password of the selected databases in the vault.  
  The app checks that it really opens the file before storing it.
- **Fix passwords…** appears when a saved password is no longer valid.
- **Show password…** and **Copy password** always go through the master password confirmation.  
  A shown password disappears after 30 seconds, and a copied one is cleared from the clipboard after 30 seconds.
- Databases without a saved password can still be opened: the app asks for it once (**Next**), with a checkbox to store it in the vault.

## 4. Wallets

The **Manage wallet** page (sidebar section **Wallet**) organizes the databases by wallet.
The wallet tree also appears in the sidebar and is mirrored in the vault groups (`Database › Wallet › …`).

- **➕ New wallet** and **＋ Subfolder** create tree nodes; they can be renamed and deleted.
- **Assigning:** from the assignment menu on the row, or by selecting several databases together.  
  Clicking a wallet in the sidebar filters the list; *No wallet* shows the unassigned ones.
- **Open all the databases of a wallet** with a single gesture from the node.
- **Automatic rules** (**➕ New rule…**): a folder is linked to a wallet and the databases found inside it are assigned on their own.  
  **Apply now** runs them immediately.
- **📊 Report…** creates an Excel file per wallet with the list of databases, **without passwords**.

## 5. Search entries

The **Search entries** page searches by title, user, URL or group across all databases **with a saved password in the vault**.
With several words, all of them must appear in the entry.

- Global hotkey **⌥⌘K** (even with the app in the background), **⌘K** inside the app: quick open to find a database and open it.
- The index is built in memory after unlocking.  
  **↻ Refresh index** rebuilds it.  
  Under the search bar *N not read* appears if some database could not be read: hover it to see the reason (usually the saved password is no longer valid).
- The index does not keep passwords.

## 6. Copy and move entries

From the search page you can transfer entries from one database to another.

1. Search the entries and tick the box on the left of each one (**Select all** for the whole list).
2. Press **Copy to…** or **Move to…**.
3. Choose the target database among those with a password in the vault and confirm.

How it works:
- Entries **always arrive as new ones**, with attachments and history.  
  If the target already has the same entry, both stay.
- **Move** removes the entries from the source only after the target has been written and reopened.  
  The removed entries go to the recycle bin of the source database, if enabled.
- Groups are recreated with the same name.  
  If the target has a group with the same name but a different identity, you will find two.
- Before writing, the app saves a copy of the modified files in the same folder (`<name>.before-merge-<date>.old.kdbx`).  
  If anything goes wrong, it puts it back.
- **KeePassXC must be closed.**  
  If it is running, the window shows **Quit KeePassXC**.
- **Put them in:** by default the entries keep their original groups.  
  You can instead choose a group of the target (or its root) from the list, which is read from the target database when you select it: all the entries go into that group, and no group is created or changed.
- Move refuses, before writing, if an entry cannot be identified with certainty (a title or group containing "/", or two entries with the same title in the same group).  
  In that case use **Copy**.

## 7. Compare and merge

On the **Open** or **Cleanup and management** page (they share the same table) select **exactly two** databases and press **⇄ Compare**.

The comparison shows the entries only in A, only in B and the different ones (with the more recent side).
From here you can:

- **⇐ Copy to A the entries only in B** / **⇒ Copy to B the entries only in A**: adds only the missing entries, without touching those already present.
- **Merge B into A…** / **Merge A into B…**: full KeePassXC merge.  
  It adds the missing entries and updates the older ones with the more recent ones; the previous version stays in the entry history.  
  A preview of the changes is shown first.

The same protections as for copying apply: a safety copy next to the file, automatic restore, KeePassXC closed.
The source is never modified.

Other actions on the same page: **📤 Export…** (a list with passwords as Excel `.xlsx` or CSV with `;`, with a checkbox to include the databases without a password; the file contains the passwords in clear text and the export asks for the master password) and the **Vault backup** card (see below).

## 8. Password health

The **Password health** page analyzes the entries of all databases with a password in the vault and shows:

- **reused** passwords (grouped);
- **weak** passwords (estimated strength) and **empty** ones;
- **expired** and **expiring** entries within 30 days;
- a summary **per wallet**.

The app does not keep the passwords: to recognize identical ones it only keeps a hash with a random salt valid for the session.

## 9. Tidy up, excluded and trash

**Tidy up** collects the files to sort out: identical copies, old copies and possible sync conflicts (OneDrive).
For each group you choose which one to keep; **Compare** opens the direct comparison.
In *Possible conflicts* (same name but different content) **⇄ Compare the two most recent** compares the two most recent versions of the group.  
Every older version also has **⤵ Merge into the most recent…**: it opens the merge window directly, with the preview of the changes.  
The older file is not modified; the same protections as for any merge apply (safety copy next to the most recent file, automatic restore, KeePassXC closed).  
If a group has more than two versions, repeat it for each one.
What you delete goes to the app's **Trash** and can be restored.

**Excluded** holds the databases and folders hidden from the list.
They are not touched on disk and they are left out of the index and of the database copies in the backups.
You exclude from the **🚫 Exclude** button on the row (or for a whole folder) and you restore from this page.

**Trash** lists the databases moved there by this app.
You can put them back where they were.

## 10. Backup and restore

The **Vault backup** card is on the **Vault** page.

**Settings**
- **📁 Choose folder…**: where to save the backups (a disk or a cloud different from the one holding the databases is recommended).
- How many backups to keep (default 30) and delete those older than N days (default 90, 0 = never).  
  The most recent one is never deleted; retention is applied at the next backup.
- **Automatic backup after every change** to the vault or to the wallets.
- **💾 Back up now** makes a manual backup.

**Content.** Every backup is a `YYYY-MM-DD_hh-mm-ss` folder with:
- `backup.zip`: the launcher vault and the app state (wallets, names, exclusions);
- `database.zip`: a copy of all the known databases (excluded ones left out).  
  Unreadable ones or those not yet downloaded from the cloud are skipped; identical files are copied once;
- `manifest.json`.

**Check.** After every backup the app runs a restore test (it extracts the zips and opens the vault).
**🔎 Check the latest** repeats it by hand and asks for the master password.

**Restore.** Choose the backup in the list and press **Restore…**.
The window offers two paths:
- **Restore the vault**: vault, wallets, names and exclusions go back to how they were.  
  First the app saves the current state in a new backup.  
  Afterwards, unlock the vault with the master password *of that time*.
- **Other KeePass databases**:
  - **At the original paths** replaces the current files (KeePassXC closed).  
    Every replaced file is first saved as `<name>.before-restore-<date>.old.kdbx`; without a safety copy it is not overwritten.
  - **Into a folder…** extracts the copies without touching the originals.

Older backups may have the databases inside `backup.zip`: the restore still reads them.

## 11. Updates and themes

- **Check for updates** (sidebar) looks for a new version.  
  Updates are installed only if they carry a valid Ed25519 signature.
- The default source is the project's GitHub releases.  
  To use another one create `update.json` in the data folder with `{"source": "<folder or URL>"}`.
- **🌐 Language** (bottom of the sidebar) chooses between *Auto* (follows macOS), English and Italiano.  
  The choice applies immediately and is saved in `language.json`.
- **🎨 Theme** (bottom of the sidebar) chooses between *Auto* (follows macOS) and the themes Slate, Paper, Solarized, Night, Graphite, Nord and High contrast.

## 12. Security

- Passwords are stored only in the encrypted vault (AES-256, Argon2id 64 MiB): never in the Keychain, never in logs, never in plain files.  
  The only exception is the export you choose yourself.
- Showing, copying and exporting a password asks for the master password again (re-confirmation every 5 minutes).
- The vault locks after 15 minutes of inactivity, when the screen locks and when the Mac goes to sleep; the clipboard is cleared after 30 seconds.
- The app files are written atomically with `0600` permissions.
- The app reads your databases read-only.  
  Writes (copy, move, merge, restore) go through `keepassxc-cli` or safety copies, never through the reading library, which drops attachment references.
- Keep the database backups in a protected place: they contain your `.kdbx` files (encrypted with their own passwords) and the vault.

## 13. Troubleshooting

| Symptom | Cause and remedy |
|---|---|
| "Quit KeePassXC before…" | Copy, move, merge and restoring original files need KeePassXC closed. Use **Quit KeePassXC** in the window, or quit it by hand (with unsaved changes it will not quit on its own). |
| "N not read" in the search | Hover the text: usually the saved password is no longer valid. Save it again with **🔑 Password…**. |
| "saved password is not valid" | The database password changed. Update it with **Fix passwords…**. |
| An entry does not show up in the search | The database has no password in the vault, it is excluded, or the index is old: **↻ Refresh index**. |
| "Merge failed, the file was restored" | The target file would not reopen after writing: the app put the safety copy back. The reason is in the message and in `launcher.log`. |
| "Move" refused | The entry has a "/" in its name or a duplicate title in the same group: use **Copy**. |
| The backup skips some databases | Cloud files not yet downloaded, or unreadable. Download them (e.g. "Always keep on this device" on OneDrive) and back up again. The log tells how many were skipped. |

**App files:** `~/Library/Application Support/KeePassXC Launcher/`.
The log is `launcher.log` (it contains no passwords) and can be attached to a report.
