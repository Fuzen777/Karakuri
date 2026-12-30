import { invoke, isTauri } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { open } from "@tauri-apps/plugin-dialog";
import type { UpdaterSnapshot } from "@fuzen/ui/core";
import type { AppInfo, Candidate, CommandSettings, Detected, Draft, HistoryEntry, IconChoice, Icons, Inspected, Installed, Notice, PatternMatch, ReleaseNotes, SearchResult, Settings, Shortcuts, Snapshot, Theme, UpdateType } from "./types";

export interface Api {
  appInfo(): Promise<AppInfo>;
  snapshot(): Promise<Snapshot>;
  dismissSuggestions(names: string[]): Promise<void>;
  saveSettings(settings: Settings): Promise<void>;
  /** Changes the window behind the page to light or dark. */
  showTheme(theme: Theme): Promise<void>;
  check(): Promise<void>;
  detect(page: string): Promise<Detected>;
  tryPattern(repository: string, tag: string, pattern: string, avoid: string[]): Promise<PatternMatch>;
  inspect(folder: string, name: string, selectedProgram?: string): Promise<Inspected>;
  /** Stays offline. */
  chooseProgram(start?: string, title?: string): Promise<string | null>;
  findProgram(file: string): Promise<Candidate>;
  findApps(folder: string): Promise<Candidate[]>;
  /** Looks for a name on GitHub. */
  search(name: string): Promise<SearchResult[]>;
  addApp(draft: Draft): Promise<string>;
  /** `null` when it was cancelled. */
  installApp(draft: Draft, shortcuts: Shortcuts): Promise<Installed | null>;
  pickProgram(path: string): Promise<void>;
  cancelInstall(): Promise<void>;
  editApp(id: string, draft: Draft, postUpdate: CommandSettings | null): Promise<void>;
  removeApp(id: string): Promise<void>;
  skipVersion(id: string, skip: boolean): Promise<void>;
  notes(id: string): Promise<ReleaseNotes[]>;
  /** Newest first. */
  history(): Promise<HistoryEntry[]>;
  icon(id: string): Promise<string | null>;
  icons(id: string): Promise<Icons>;
  chooseIcon(id: string, choice: IconChoice): Promise<void>;
  /** Keeps a copy of it. */
  choosePicture(id: string, path: string): Promise<void>;
  update(id: string, once?: UpdateType): Promise<void>;
  updateAll(): Promise<void>;
  restore(id: string): Promise<void>;
  cancel(id: string): Promise<void>;
  confirm(id: string): Promise<void>;
  askToCloseAgain(id: string): Promise<void>;
  protect(id: string, path: string): Promise<void>;
  openApp(id: string): Promise<void>;
  openFolder(id: string): Promise<void>;
  openPage(id: string): Promise<void>;
  openLink(url: string): Promise<void>;
  chooseFolder(title: string, start?: string): Promise<string | null>;
  chooseFile(title: string, start?: string): Promise<string | null>;
  findPicture(): Promise<string | null>;
  onChanged(react: () => void): () => void;
  onNotice(react: (notice: Notice) => void): () => void;
  /** Stands in for the updater and the release notes in a browser. */
  pretend?: { updater: UpdaterSnapshot | null; changelog: string };
}

function follow<T>(event: string, react: (payload: T) => void): () => void {
  const listening = listen<T>(event, ({ payload }) => react(payload));
  return () => void listening.then((stop) => stop());
}

const desktop: Api = {
  appInfo: () => invoke("app_info"),
  snapshot: () => invoke("snapshot"),
  dismissSuggestions: (names) => invoke("dismiss_suggestions", { names }),
  saveSettings: (settings) => invoke("save_settings", { settings }),
  showTheme: (theme) => invoke("show_theme", { theme }),
  check: () => invoke("check"),
  detect: (page) => invoke("detect", { page }),
  tryPattern: (repository, tag, pattern, avoid) => invoke("try_pattern", { repository, tag, pattern, avoid }),
  inspect: (folder, name, selectedProgram) => invoke("inspect", { folder, name, selectedProgram }),
  chooseProgram: (start, title = "Choose the App’s Program") => open({ title, defaultPath: start, filters: [{ name: "Programs", extensions: ["exe"] }] }),
  findProgram: (file) => invoke("find_program", { file }),
  findApps: (folder) => invoke("find_apps", { folder }),
  search: (name) => invoke("search", { name }),
  addApp: (draft) => invoke("add_app", { draft }),
  installApp: (draft, shortcuts) => invoke("install_app", { draft, shortcuts }),
  pickProgram: (path) => invoke("pick_program", { path }),
  cancelInstall: () => invoke("cancel_install"),
  editApp: (id, draft, postUpdate) => invoke("edit_app", { id, draft, postUpdate }),
  removeApp: (id) => invoke("remove_app", { id }),
  skipVersion: (id, skip) => invoke("skip_version", { id, skip }),
  notes: (id) => invoke("notes", { id }),
  history: () => invoke("history"),
  icon: (id) => invoke("app_icon", { id }),
  icons: (id) => invoke("icons", { id }),
  chooseIcon: (id, choice) => invoke("choose_icon", { id, choice }),
  choosePicture: (id, path) => invoke("choose_picture", { id, path }),
  update: (id, once) => invoke("update_app", { id, once: once ?? null }),
  updateAll: () => invoke("update_all"),
  restore: (id) => invoke("restore_app", { id }),
  cancel: (id) => invoke("cancel_update", { id }),
  confirm: (id) => invoke("confirm_update", { id }),
  askToCloseAgain: (id) => invoke("ask_to_close_again", { id }),
  protect: (id, path) => invoke("protect_folder", { id, path }),
  openApp: (id) => invoke("open_app", { id }),
  openFolder: (id) => invoke("open_app_folder", { id }),
  openPage: (id) => invoke("open_app_page", { id }),
  openLink: (url) => invoke("open_link", { url }),
  chooseFolder: (title, start) => open({ directory: true, title, defaultPath: start || undefined }),
  chooseFile: (title, start) => open({ title, defaultPath: start || undefined }),
  findPicture: () => open({ title: "Choose a Picture", filters: [{ name: "Pictures", extensions: ["ico", "png"] }] }),
  onChanged: (react) => follow("changed", react),
  onNotice: (react) => follow("notice", react),
};

export const inDesktopApp = isTauri();

/** The real app, or a pretend one when the page is opened in a browser during development. */
export let api = desktop;

export async function prepareApi(): Promise<void> {
  if (!inDesktopApp && import.meta.env.DEV) {
    api = (await import("./demo")).demo;
  }
}
