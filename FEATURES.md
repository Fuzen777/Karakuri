# Karakuri Features

## Library

- **Suggest Apps From the Clipboard** - Off by default under Settings → New Apps. While Karakuri runs, including in the tray, copy one or more GitHub links separated by whitespace. Pending keeps only untracked repository names across restarts. Add opens setup for each selected app in turn. Cancel leaves unfinished suggestions available. Dismiss one, selected or all suggestions, or copy a link again to bring it back. Turning monitoring off keeps the list. Suggestions stay local until you start setup.
- **Any GitHub App** - Paste the address of an app's GitHub page. The app finds its releases and suggests the right file: a zip or a 7z, a program that runs without installing, or an installer.
- **Add App Progress** - Follow three steps to add an existing app or two to install one. Completed steps turn green, and the form slides forward or back unless you prefer reduced motion.
- **Find Apps in a Folder** - Choose a folder to scan its app folders, or choose one `.exe` to use its containing folder and the selected program. Lists matches with the GitHub page, file, program and version it worked out for each. The results scroll independently so the folder picker and Add button stay visible. Select All ticks only apps ready to add. Select None clears the selection. You can edit each app first. It never searches GitHub for a name unless you click Search GitHub on that app.
- **Install It for Me** - Add App can also install an app you don't have yet: it's downloaded into its own folder, with shortcuts in the Start Menu and on the desktop if you want them.
- **Three Views** - List, Cards or Tiles, with each program's own icon.
- **Change an App's Icon** - Use the folder's icon, the program's, or a picture of yours. Programs that only have a default icon, such as Node.js or Electron ones, show their folder's by themselves.
- **Grouped by Status** - Needs You, Updates Available and Up to Date. Click a heading to collapse its group.
- **Double Click to Launch** - Starts an app from the library, in any view.
- **Release Notes** - Notes written in any style are shown in one layout, for every version between yours and the newest. Hover over a tile or focus it with the keyboard to reveal the Release Notes button.
- **Skip a Version** - Stops offering it until the next one, or until you choose Stop Skipping.

## Updating

- **Post-Update Command** - Off by default in Edit App. Choose a trusted executable and enter one argument per field. The working folder defaults to the app folder and the timeout to 60 seconds (1–300). Approve the exact command on each PC and after changes. It runs with your Windows permissions and can change protected files and other apps. Arguments are saved in the library.
- **Command Results** - After a successful zip, 7z or standalone program update, the command runs once before reopening. It skips first installs, installers and restores. A failure keeps the new version and leaves the app closed with an Open App action. Update History retains the exit code when available and the last 4 KiB each of standard output and error. Interrupted commands never run again automatically.
- **One Click** - Downloads, checks, unpacks, closes the app, replaces its files, then reopens it if it was open.
- **Edit Pattern** - Click the parts of the file's name that change between versions, or type the pattern yourself. You can also list words to avoid, such as arm64.
- **Protected Files and Folders** - Never changed, moved or deleted. Folders that look like your data are suggested when you add an app.
- **Merge or Clean** - Merge replaces the app's own files and leaves the rest. Clean empties the folder into the backup first, except dotfiles, unless you turn that off. The default is in Settings, and each app can have its own.
- **First Update Review** - An app's first update shows what will change before touching anything.
- **Single Programs** - An app that is just one program has only that file replaced. Other programs in its folder can stay open.
- **Installers** - Inno Setup, NSIS and MSI installers run without anything to click, and others open their own window. Windows may ask for permission. These updates can't be restored, and nothing can be protected from them.
- **Restore** - The previous version is kept until the next update, and can be put back.
- **Sort By** - Orders the library by name, last update, latest release or author. Sorting by author also groups each author's apps.
- **Update History** - Every update, restore and failure, with its versions and time, for all apps or for one. It's kept for good, even after an app leaves the library.
- **Never Forced** - An app that doesn't close is left alone, and its update goes on once it does.
- **Safe from Interruptions** - An update cut short by a crash or a power cut while files are replaced is undone at the next start.
- **Goes On Where It Stopped** - An update interrupted while downloading continues when Karakuri starts again, and only downloads the rest. A lost connection is tried again a few times first. If it can't continue, you're asked before anything is downloaded twice.
- **Interrupted Installers** - Karakuri asks before quitting while an app's own installer runs. If it was closed anyway, it tells you at the next start that the app may be incomplete.

## Background

- **Checks by Itself** - Twice a day by default, from the tray.
- **Notifications** - On the desktop while you're elsewhere, with a history behind the bell.
- **Start with Windows** - Optional, straight to the tray.

## Karakuri Itself

- **Updates Itself** - Looks for its own new version once a day, and shows it in the title bar and in Settings. You choose whether it only tells you, downloads it, or also restarts by itself while you're elsewhere. Downloads are checked against Karakuri's signature first. Starts with the first release on GitHub.
- **Never in the Middle of an Update** - Karakuri waits for an app whose files are being replaced, or whose installer is running, before it restarts. Downloads go on after the restart.
- **What's New** - Opens once after an update, and stays in Settings.
- **Setup Program** - Installs, upgrades, repairs and uninstalls Karakuri, or extracts a portable copy that keeps its library beside itself. Uninstalling keeps your library unless you choose to delete it.

## Appearance

- **Dark and Light** - Follows Windows, or the one you choose.
- **Window Transparency** - Mica, Mica Alt or Acrylic, on the versions of Windows that have them, with a slider for how clear it is. Dark and Light each keep their own. Menus and dialogs stay solid.

## Not Yet

- Private repositories, and sites other than GitHub.
