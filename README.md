# Karakuri (からくり)

*Plenty of great apps live on GitHub. Most of them have no idea a new version came out.*

![Karakuri’s library, with apps that need a review, have an update or are up to date](docs/library.png)

You know the routine : find the release, pick the right file out of twelve, download it, extract it, close the app, replace its folder without wiping your settings, open it again. Then do it all over next week.

Karakuri (からくり : Japanese clockwork automata) is a small Windows tray app that does that for you. Give it the GitHub page of an app and where it lives on your PC, and it checks for new versions in the background. One click downloads the update, checks it, closes the app, replaces its files and opens it again.

Below is a quick tour ; [FEATURES.md](FEATURES.md) has the full breakdown if you want every detail.

*Karakuri is still in early development, with no outside user reports yet. There’s no download either for now, so you have to build it yourself.*

## Adding Apps

- **Add App** - Paste the address of a GitHub page. Karakuri finds the releases and suggests the right file, whether it’s a zip, a 7z, a single program or an installer. If you don’t have the app yet, it can install it for you too.
- **Find Apps in a Folder** - Point it at the folder where you keep your apps, and it lists the ones it could match with a GitHub page. You tick the ones you want.

If it picks the wrong file, edit the pattern : click the parts of the name that change between versions, or type it yourself. You can also list words to avoid, such as `arm64`.

## Your Files Stay Yours

Some apps keep their data right next to their program, so replacing the folder blindly is a good way to lose everything. Folders that look like your data are suggested when you add an app ; whatever you protect is never changed, moved or deleted.

An app’s first update stops before touching anything and shows you what it’s about to do :

![The review of a first update : what is kept, replaced, removed and backed up](docs/review.png)

- **Merge or Clean** - Merge replaces the app’s own files and leaves the rest alone. Clean moves nearly everything that isn’t protected into the backup first, for apps that break when old files linger.
- **Restore** - The previous version is kept until the next update, so you can go back. That’s the program only : if the new version upgraded your data, the old one may not open it anymore.
- **Never Forced** - An app is asked to close. If it doesn’t, its update waits.
- **Interruptions** - If your PC crashes while files are being replaced, the update is undone the next time Karakuri starts. A download that was cut off picks up where it stopped.

Updates that come as an installer are the exception : the installer does its own thing, so Karakuri can’t protect files or restore the previous version.

## Release Notes

Everyone writes theirs differently. Karakuri shows them all in the same layout, for every version between yours and the newest :

![Release notes of two versions, sorted into Features and Fixed](docs/release-notes.png)

Not interested in a version ? Skip it, and you won’t hear about it until the next one.

## Technical

### Requirements

Windows 11, 64-bit. Windows 10 should work, though I haven’t tested it.

### Known Limitations

- Public GitHub repositories only ; no private ones, and no other sites.
- Apps in a folder that needs administrator permission, such as Program Files, can only be updated through their installer.
- Karakuri doesn’t update itself yet.

### Building

Requires [Rust](https://rustup.rs/) (MSVC), [Node.js](https://nodejs.org/) and Visual Studio’s C++ build tools.

```powershell
cd karakuri
npm ci
npm run tauri build -- --no-bundle
```

The app ends up in `target\release\Karakuri.exe`. `Scripts\Dev.cmd` runs it with live reload, and `Scripts\Check.cmd` runs every check and test.

## Credits and License

Built with [Tauri](https://tauri.app/), [React](https://react.dev/), [Lucide](https://lucide.dev/) and [Fuzen-Kit](https://github.com/Fuzen777/Fuzen-Kit). The licenses of everything else are in [THIRD-PARTY-NOTICES.md](THIRD-PARTY-NOTICES.md).

Karakuri is licensed under [MIT](LICENSE).
