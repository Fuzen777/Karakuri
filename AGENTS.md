# AGENTS

## Introduction

Karakuri updates third-party Windows apps from their GitHub releases.

## Layout

| Path | Contents |
| --- | --- |
| `engine` | `update-engine`: releases, downloads, archives, the plan of an update, and applying, undoing and restoring it. Knows nothing of a library. |
| `core` | `updater-core`: the library, checks, reviews and the steps of an update, reported as events. No window code. |
| `karakuri/src-tauri` | The Tauri 2 shell: window, tray, notifications and commands. |
| `karakuri/src` | The React 19 window, using `@fuzen/ui`. `demo.ts` is a pretend library for a browser. |

## Building and Testing

- `Scripts\Check.cmd` runs every check, then, passed or not, deletes old builds of our own crates from the build folder with `Scripts\Prune-Build.ps1` and keeps the checks' exit code. Deletes old builds of our own crates from the build folder (copied from Tsundoku's). `-WhatIf` only lists. The daily Cap Build Folders task runs it too.
- `npm ci`, then `npm run tauri build -- --no-bundle` in `karakuri` builds the app.
- `Scripts\Karakuri - Build-Portable.cmd` publishes the portable copy. Both Build-Portable scripts need a `Publish-Portable.ps1` that isn't in this repo.
- `Scripts\Karakuri Dev - Build-Portable.cmd` publishes Karakuri Dev apart from the daily copy, and `Scripts\Dev.cmd` runs it with live reload. After changing the app icon, redraw Dev's with Fuzen-Kit's `scripts/dev-icon.mjs` into `karakuri/src-tauri/icons/dev/` and `karakuri/public/icon-dev.svg`.
- `npm run dev`, then `http://localhost:1436`, shows the window with the pretend library. `?view=`, `?theme=`, `?empty` and `?dev` change it, `?self=available` (or `downloading`, `ready`, `failed`) shows an update of Karakuri itself, and `?updated` its What's New.
- `Scripts\Karakuri Dev - Build-Installer.cmd` packs Karakuri Dev into its own setup program. `installer.json` says what goes in, and the packager comes from the Fuzen-Kit tag in `Cargo.toml`.
- `.github/workflows/release.yml` builds the setup program and the portable zip. Started without a tag, it signs and publishes nothing. `Scripts\New-Signing-Key.ps1` makes the key it signs with, once.
- A Dev build, which every debug build is, keeps its library apart, or in `KARAKURI_DATA` when set.
- `cargo run --release -p update-engine --example trial` tries a real release on a copy of an app. Never point it at an app in use.

## Rules

- **Never change a protected file or anything in a protected folder**, and never force an app to close.
- Any change to `engine/src/apply.rs` needs the interruption tests, which stop an update after every step.
- A folder being updated holds `.karakuri`: the backup, the journal and the lock. Nothing is unpacked while a journal is there, since recovery needs it.
- **Karakuri Dev never changes an app the daily version has.** The daily version lists its folders in `%LocalAppData%\io.github.fuzen777.karakuri\tracked-apps.json`, and Dev asks `core/src/neighbor.rs` before each change. Without that list, it changes nothing. Anything new that writes to an app's folder has to ask too.
- **Nothing is downloaded twice without asking.** A partial download is only continued when the note beside it names the same file, and by itself only when GitHub has a checksum for it.
- **An installer never runs by itself after a restart**, not even one that was only being downloaded.
- **Zip and 7z go through the same checks** in `engine/src/archive.rs`, before and while unpacking. 7z is read by `sevenz-rust2` (Apache-2.0, pure Rust), built without decryption and held to 1 GB of memory.
- **Finding apps in a folder only reads, and stays offline** (`core/src/finder.rs`). A name is only sent to GitHub's search when the user clicks Search on that app, and links that may lead to a library are never ticked by themselves.
- **An app's icon is only a picture shown for it.** Nothing in its folder changes. The icon a folder's `desktop.ini` names is read from local drives only, since looking on another computer tells it who is asking.
- **`history.jsonl` is only ever added to**, one line per update that ended. App ids found in it are never given to another app.
- Release notes come from strangers: they're parsed as text, and only web links open.

- **Karakuri never replaces itself while an app's files are changing.** Anything new that changes them has to call `begin_change` first, since the updater only waits for those.
- **Karakuri only updates itself once `tauri.conf.json` has a public key.** Losing the private one means no installed copy can be updated again.
- **The setup program only closes and cleans up the copy it changes**: `--close-this-copy` and `--before-uninstall` compare paths, since a portable copy may be the one that's open or starts with Windows.

## Data Storage

`library.json`, `releases.json`, `history.jsonl`, the pictures in `icons` and Karakuri's own downloaded update in `updates`, in `data` beside a portable copy, or in `%LocalAppData%\io.github.fuzen777.karakuri`. Karakuri Dev always uses `%LocalAppData%\io.github.fuzen777.karakuri.dev`.
