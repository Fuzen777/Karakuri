import type { UpdaterPhase, UpdaterSnapshot } from "@fuzen/ui/core";
import type { Api } from "./api";
import type { DetectedFile, Draft, HistoryEntry, Review, Settings, Snapshot, Status, TrackedApp } from "./types";

/** A pretend library for looking at the window in a browser. Never part of a build. */
const MB = 1_000_000;
const query = new URLSearchParams(window.location.search);

const review: Review = {
  updateType: "merge",
  installed: { count: 3278, first: ["example_client.exe", "example_server.exe", "lib/base_library.zip"] },
  replaced: 3259,
  removed: { count: 1, first: ["lib/static/build_files/macos/mpv_dylib_gatherer.py"] },
  unknown: { count: 20, first: ["lib/help/assets/javascripts/bundle.d7400e89.min.js"] },
  links: [],
  protected: ["db"],
  worthProtecting: [],
  backupSize: 806 * MB,
  running: true,
  checksum: true,
  installer: null,
};

function pretend(id: string, name: string, repository: string, installed: string, latest: string, status: Status, more: Partial<TrackedApp> = {}): TrackedApp {
  return {
    id, name, repository, installed, latest, status,
    pattern: "*.zip", avoid: [], folder: `D:\\Apps\\${name}`, program: `${name}.exe`, protected: [], updateType: null, reopen: true, preReleases: false, icon: { kind: "automatic" },
    downloadSize: 40 * MB, kind: "archive", releasedAt: null, updatedAt: null, hasUpdate: installed !== latest, skipped: false, restorable: null, checkProblem: null, ...more,
  };
}

const state: Snapshot = {
  suggestions: query.has("pending") ? ["maker/Lantern", "studio/ClipCutter", "someone/Notebook"] : [],
  apps: [
    pretend("example", "Example Studio", "examplestudio/example", "v694a", "v700", { kind: "update" }, { updatedAt: 1_795_000_000, releasedAt: "2026-12-23T18:00:00Z", protected: ["db"], pattern: "Example.Studio.*.-.Windows.-.Extract.only.zip", downloadSize: 343 * MB }),
    pretend("sharex", "ShareX", "ShareX/ShareX", "v17.0.0", "v18.0.1", { kind: "working", step: query.has("resuming") ? "resuming" : "downloading", done: 21 * MB, total: 62 * MB, restoring: false }),
    pretend("imageglass", "ImageGlass", "d2phap/ImageGlass", "9.3.2.520", "9.3.2.520", { kind: "current" }, { updatedAt: 1_798_000_000, releasedAt: "2026-10-01T18:00:00Z" }),
    pretend("obs", "OBS Studio", "obsproject/obs-studio", "31.0.3", "32.0.0", { kind: "failed", restoring: false, interrupted: true, message: "The connection to GitHub was lost. The update goes on where it stopped when you try again, or when Karakuri starts next.", detail: "the download was interrupted: the download stopped" }, { downloadSize: 170 * MB }),
    pretend("notepad", "Notepad++", "notepad-plus-plus/notepad-plus-plus", "v8.8.1", "v8.8.3", { kind: "blocked", restoring: false }),
    pretend("ditto", "Ditto", "sabrogden/Ditto", "3.25.76", "3.25.76", { kind: "done", from: "3.24.0", to: "3.25.76", restored: false }, { restorable: "3.24.0", updatedAt: 1_797_000_000, releasedAt: "2026-12-27T18:00:00Z" }),
    pretend("everything", "A Program with a Very Long Name for Its Tile", "someone-with-a-long-name/a-very-long-repository-name", "1.2.0", "1.3.0", { kind: "review", review: { ...review, protected: [], worthProtecting: query.has("installer") ? [] : ["profiles"], checksum: false, installer: query.has("installer") ? { silent: true } : null } }),
  ],
  settings: { theme: "dark", backdrop: query.has("mica") ? "mica" : "solid", backdropStrength: 80, view: "cards", sort: "name", collapsedGroups: [], defaultUpdateType: "merge", keepDotfiles: true, checkHours: 12, notify: true, watchClipboard: false, keepInTray: true, startWithWindows: false, appsFolder: null, shortcuts: { startMenu: true, desktop: true }, selfUpdate: "notify", showWhatsNew: true, seenVersion: query.has("updated") ? "0.2.0" : "0.4.0" },
  installing: null,
  checking: false,
  checkedAt: Math.floor(Date.now() / 1000) - 720,
};

const hoursAgo = (hours: number) => Math.floor(Date.now() / 1000) - hours * 3600;
const past = (hours: number, app: string | null, name: string, from: string, to: string, outcome: HistoryEntry["outcome"] = { kind: "updated" }): HistoryEntry => ({ at: hoursAgo(hours), app, name, repository: `${name}/${name}`, from, to, outcome });
const HISTORY: HistoryEntry[] = [
  past(0.1, "ditto", "Ditto", "3.24.0", "3.25.76"),
  past(0.5, "obs", "OBS Studio", "31.0.3", "32.0.0", { kind: "failed", restoring: false, message: "The connection to GitHub was lost. The update goes on where it stopped when you try again, or when Karakuri starts next." }),
  past(26, "imageglass", "ImageGlass", "9.3.1.314", "9.3.2.520"),
  past(27, "example", "Example Studio", "v696", "v694a", { kind: "restored" }),
  past(200, null, "A Removed App", "1.0", "1.1"),
  past(900, "example", "Example Studio", "v690", "v696"),
];

const NOTES = `# Version 700

## duplicates auto-resolution

* fixed a crash when several rules ran at once
* the **review panel** now shows [how pairs were decided](https://example.com)

### misc

* updated the help pages
* \`example_client\` starts a little faster`;

if (query.get("empty") !== null) state.apps = [];
const theme = query.get("theme");
if (theme) state.settings.theme = theme as Settings["theme"];
const view = query.get("view");
const sort = query.get("sort");
if (sort) state.settings.sort = sort as Settings["sort"];
if (view) state.settings.view = view as Settings["view"];

let changed = () => {};
let answer: (program: string | null) => void = () => {};
const pause = (milliseconds: number) => new Promise((done) => setTimeout(done, milliseconds));

function set(id: string, status: Status, more: Partial<TrackedApp> = {}) {
  state.apps = state.apps.map((app) => (app.id === id ? { ...app, ...more, status } : app));
  changed();
}

async function work(id: string, restoring = false) {
  const app = state.apps.find((candidate) => candidate.id === id)!;
  for (let done = 0; done <= 10; done += 1) {
    set(id, { kind: "working", step: restoring ? "replacing" : "downloading", done: done * 34 * MB, total: 343 * MB, restoring });
    await pause(150);
  }
  if (restoring) set(id, { kind: "done", from: app.installed, to: app.restorable!, restored: true }, { installed: app.restorable!, restorable: null, hasUpdate: true, skipped: true });
  else set(id, { kind: "review", review: id === "example" ? review : { ...review, protected: [], running: false, installer: query.has("installer") ? { silent: true } : null } });
}

const FILES: DetectedFile[] = [
  { name: "Example.Studio.700.-.Windows.-.Extract.only.zip", size: 343 * MB, pattern: "Example.Studio.*.-.Windows.-.Extract.only.zip", kind: "archive" },
  { name: "Example.Studio.700.-.Windows.-.Extract.only.debug.zip", size: 402 * MB, pattern: "Example.Studio.*.-.Windows.-.Extract.only.debug.zip", kind: "archive" },
  { name: "Example.Studio.700.-.Windows.-.Installer.exe", size: 257 * MB, pattern: "Example.Studio.*.-.Windows.-.Installer.exe", kind: "installer" },
  { name: "Example.Studio.700.-.Linux.-.Executable.tar.zst", size: 310 * MB, pattern: "Example.Studio.*.-.Linux.-.Executable.tar.zst", kind: null },
];

function forgetSuggestion(repository: string) {
  state.suggestions = state.suggestions.filter((name) => name.toLowerCase() !== repository.toLowerCase());
}

const toDraft = (draft: Draft): TrackedApp => ({ ...draft, id: draft.repository, icon: { kind: "automatic" }, latest: "v700", downloadSize: 343 * MB, kind: "archive", releasedAt: null, updatedAt: null, hasUpdate: draft.installed !== "v700", skipped: false, restorable: null, status: { kind: draft.installed === "v700" ? "current" : "update" }, checkProblem: null });

const CHANGELOG = `# Changelog

## 0.5.0 - 2027-01-20

### Features

- **Pinned Apps** - Keep the apps you care about at the top.

### Fixed

- **Long Names** - They no longer push the buttons away.

## 0.4.0 - 2027-01-10

### Features

- **Update History** - See every update Karakuri made, and what went wrong with the others.
- **Find Apps in a Folder** - Point Karakuri at a folder and tick what it should update.

### Improved

- **Interrupted Downloads** - They go on where they stopped.

## 0.3.0 - 2027-01-04

### Fixed

- **Release Notes** - The notes of an app you just added show at once.

## 0.2.0 - 2026-12-30

First public release.
`;

const phase = query.get("self") as UpdaterPhase | null;
const updater: UpdaterSnapshot = {
  phase: phase ?? "upToDate", mode: "notify", copyKind: "installed", canSelfUpdate: true, currentVersion: "0.4.0", downloadedBytes: phase === "downloading" ? 3.4 * MB : 0, lastCheckedAt: new Date(Date.now() - 720_000).toISOString(),
  ...(phase ? { targetVersion: "0.5.0", releaseDate: "2027-01-20", sizeBytes: 7.9 * MB, sourceLabel: "GitHub Setup Program", notes: CHANGELOG.split("## 0.5.0 - 2027-01-20")[1]!.split("## 0.4.0")[0]! } : {}),
  ...(phase === "failed" ? { errorMessage: "Couldn't install v0.5.0. Kept v0.4.0.", errorDetail: "The signature doesn't match." } : {}),
};

export const demo: Api = {
  pretend: { updater: query.has("dev") ? null : updater, changelog: CHANGELOG.slice(CHANGELOG.indexOf("## 0.4.0")) },
  appInfo: async () => ({ version: "0.4.0", isDev: query.has("dev"), dataFolder: "D:\\Apps\\Karakuri\\data", updatesItself: !query.has("dev") }),
  snapshot: async () => structuredClone(state),
  dismissSuggestions: async (names) => {
    state.suggestions = state.suggestions.filter((name) => !names.includes(name));
    changed();
  },
  saveSettings: async (settings) => { state.settings = settings; changed(); },
  showTheme: async () => {},
  check: async () => { state.checking = true; changed(); await pause(900); state.checking = false; state.checkedAt = Date.now() / 1000; changed(); },
  detect: async (page) => {
    await pause(400);
    if (!page.includes("github.com")) throw "That isn't a GitHub address. It should look like https://github.com/owner/app.";
    const [, owner, name] = /github\.com\/([^/]+)\/([^/]+)/.exec(page) ?? [];
    return {
      repository: `${owner}/${name}`, name: name === "example" ? "Example" : name, tag: "v700", preRelease: false, tags: ["v700", "v699", "v698", "v694a"],
      files: FILES,
    };
  },
  tryPattern: async (_repository, _tag, pattern, avoid) => {
    const expression = new RegExp(`^${pattern.split("*").map((piece) => piece.replace(/[.+?^${}()|[\]\\]/g, "\\$&")).join(".*")}$`, "i");
    const matching = FILES.filter((file) => file.kind && expression.test(file.name) && !avoid.some((word) => file.name.toLowerCase().includes(word.toLowerCase()))).map((file) => file.name);
    return { matching, picked: [...matching].sort((left, right) => left.length - right.length)[0] ?? null };
  },
  inspect: async (_folder, _name, selectedProgram) => {
    await pause(300);
    const programs = [{ path: "example_client.exe", version: "694a" }, { path: "example_server.exe", version: null }];
    if (selectedProgram) programs.unshift({ path: selectedProgram, version: "699" });
    return { programs, folders: ["db", "lib"], worthProtecting: ["db"], writable: true };
  },
  chooseProgram: async () => "D:\\Apps\\Example\\example.exe",
  findProgram: async (file) => {
    const separator = file.lastIndexOf("\\");
    return { folder: file.slice(0, separator), selectedProgram: file.slice(separator + 1), name: "Example", repository: "examplestudio/example", isSure: true };
  },
  findApps: async (folder) => {
    await pause(500);
    const at = (name: string, repository: string | null, isSure: boolean) => ({ folder: `${folder}\\${name}`, name, repository, isSure });
    return [at("Example", "examplestudio/example", true), at("Lantern", "someone/Lantern", true), at("Block Launcher", "someone/block-launcher", false), at("ClipCutter", null, false), at("ShareX", null, false)];
  },
  search: async (name) => { await pause(300); return name === "ShareX" ? [] : [{ repository: `maker/${name.toLowerCase()}`, about: "Cuts clips out of videos", stars: 31204 }, { repository: `someone/${name}-portable`, about: null, stars: 12 }]; },
  addApp: async (draft) => { forgetSuggestion(draft.repository); state.apps = [...state.apps, toDraft(draft)]; changed(); return draft.repository; },
  installApp: async (draft) => {
    const picking = new Promise<string | null>((done) => { answer = done; });
    let cancelled = false;
    void picking.then((path) => { cancelled = path === null; });
    for (let done = 0; done <= 10 && !cancelled; done += 1) {
      state.installing = { name: draft.name, step: "downloading", done: done * 34 * MB, total: 343 * MB, programs: [] };
      changed();
      await pause(60);
    }
    if (!cancelled) state.installing = { ...state.installing!, step: "unpacking", programs: [{ path: "example_client.exe", version: "700" }, { path: "example_server.exe", version: null }] };
    changed();
    const program = await picking;
    state.installing = null;
    if (program) forgetSuggestion(draft.repository);
    if (program) state.apps = [...state.apps, toDraft({ ...draft, program, installed: "v700" })];
    changed();
    return program ? { id: draft.repository, missedShortcuts: false } : null;
  },
  pickProgram: async (path) => answer(path),
  cancelInstall: async () => answer(null),
  editApp: async (id, draft, postUpdate) => {
    forgetSuggestion(draft.repository);
    state.apps = state.apps.map((app) => (app.id === id ? { ...app, ...draft, postUpdate, commandApproved: Boolean(postUpdate) } : app));
    changed();
  },
  removeApp: async (id) => { state.apps = state.apps.filter((app) => app.id !== id); changed(); },
  skipVersion: async (id, skip) => set(id, { kind: skip ? "current" : "update" }, { skipped: skip }),
  notes: async () => [{ tag: "v700", date: "2026-12-23T18:00:00Z", body: NOTES }, { tag: "v699", date: "2026-12-16T18:00:00Z", body: "Small fixes only." }],
  history: async () => HISTORY.filter((entry) => entry.app === null || state.apps.some((app) => app.id === entry.app)),
  icon: async (id) => (state.apps.find((app) => app.id === id)?.icon.kind === "folder" ? "/icon-dev.svg" : id === "example" || id === "imageglass" ? "/favicon.svg" : null),
  icons: async (id) => ({ automatic: "/favicon.svg", folder: id === "example" ? "/icon-dev.svg" : null, program: "/favicon.svg", picture: state.apps.find((app) => app.id === id)?.icon.kind === "picture" ? "/icon-dev.svg" : null }),
  chooseIcon: async (id, icon) => { state.apps = state.apps.map((app) => (app.id === id ? { ...app, icon } : app)); changed(); },
  choosePicture: async (id, file) => { state.apps = state.apps.map((app) => (app.id === id ? { ...app, icon: { kind: "picture", file } } : app)); changed(); },
  update: async (id) => void work(id),
  updateAll: async () => state.apps.filter((app) => app.status.kind === "update").forEach((app) => void work(app.id)),
  restore: async (id) => void work(id, true),
  cancel: async (id) => {
    const app = state.apps.find((candidate) => candidate.id === id)!;
    set(id, { kind: app.installed === app.latest ? "current" : "update" });
  },
  confirm: async (id) => {
    const app = state.apps.find((candidate) => candidate.id === id)!;
    set(id, { kind: "done", from: app.installed, to: app.latest!, restored: false }, { installed: app.latest!, restorable: app.installed, hasUpdate: false });
  },
  askToCloseAgain: async (id) => set(id, { kind: "working", step: "closing", done: 0, total: 0, restoring: false }),
  protect: async (id, path) => {
    const app = state.apps.find((candidate) => candidate.id === id)!;
    if (app.status.kind === "review") set(id, { kind: "review", review: { ...app.status.review, protected: [path], worthProtecting: [] } }, { protected: [path] });
  },
  openApp: async () => { throw "This is only a preview."; },
  openFolder: async () => {},
  openPage: async () => {},
  openLink: async () => {},
  chooseFolder: async (title) => (title.includes("Protect") ? "D:\\Example Studio\\profiles" : title.includes("Apps Folder") || title.includes("Your Apps") ? "D:\\Apps" : "D:\\Example Studio"),
  chooseFile: async () => "D:\\Example Studio\\settings.ini",
  findPicture: async () => "D:\\Pictures\\icon.png",
  onChanged: (react) => { changed = react; return () => {}; },
  onNotice: () => () => {},
};
