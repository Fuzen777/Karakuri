import type { UpdateMode } from "@fuzen/ui/core";

import type { Backdrop } from "@fuzen/ui/core";

export type Theme = "auto" | "light" | "dark";
export type View = "list" | "cards" | "tiles";
export type Sort = "name" | "lastUpdated" | "latestRelease" | "author";
export type Group = "pending" | "needsYou" | "updates" | "current";
/** An app's folder, and the page it seems to come from. */
export interface Candidate {
  selectedProgram?: string;
  folder: string;
  name: string;
  repository: string | null;
  isSure: boolean;
}

export interface SearchResult {
  repository: string;
  about: string | null;
  stars: number;
}

export type Kind = "archive" | "program" | "installer";
export type UpdateType = "merge" | "clean";

export interface Settings {
  theme: Theme;
  /** Only starts off the choices each theme now keeps in the window. */
  backdrop: Backdrop;
  /** How clear it was, in percent. */
  backdropStrength: number;
  view: View;
  sort: Sort;
  collapsedGroups: Group[];
  defaultUpdateType: UpdateType;
  keepDotfiles: boolean;
  checkHours: number;
  notify: boolean;
  watchClipboard: boolean;
  keepInTray: boolean;
  startWithWindows: boolean;
  /** Where new apps get their own folder. */
  appsFolder: string | null;
  /** What an install starts out with. */
  shortcuts: Shortcuts;
  /** What Karakuri does about its own new versions. */
  selfUpdate: UpdateMode;
  showWhatsNew: boolean;
  /** The version whose What's New was last seen. */
  seenVersion: string | null;
}

export interface Shortcuts {
  startMenu: boolean;
  desktop: boolean;
}

/** How far an install is. */
export interface Installing {
  name: string;
  step: Step;
  done: number;
  total: number;
  /** One has to be picked before it goes on. Empty otherwise. */
  programs: FoundProgram[];
}

export interface Installed {
  id: string;
  missedShortcuts: boolean;
}

export interface FoundProgram {
  path: string;
  version: string | null;
}

export interface Draft {
  name: string;
  repository: string;
  pattern: string;
  /** Text the file's name must not have. */
  avoid: string[];
  folder: string;
  program: string;
  protected: string[];
  /** `null` follows Settings. */
  updateType: UpdateType | null;
  reopen: boolean;
  preReleases: boolean;
  installed: string;
}

export interface Files {
  count: number;
  first: string[];
}

export interface Review {
  updateType: UpdateType;
  installed: Files;
  replaced: number;
  removed: Files;
  unknown: Files;
  links: string[];
  protected: string[];
  worthProtecting: string[];
  backupSize: number;
  running: boolean;
  checksum: boolean;
  /** Set when an installer does the work, which knows by itself what it changes. */
  installer: { silent: boolean } | null;
}

export type Step = "waiting" | "downloading" | "resuming" | "unpacking" | "closing" | "replacing" | "postUpdate" | "installing";

export type Status =
  | { kind: "current" }
  | { kind: "update" }
  | { kind: "working"; step: Step; done: number; total: number; restoring: boolean }
  | { kind: "review"; review: Review }
  | { kind: "blocked"; restoring: boolean }
  | { kind: "failed"; message: string; detail: string; restoring: boolean; interrupted: boolean }
  | { kind: "done"; from: string; to: string; restored: boolean };

/** Where an app's icon comes from. Automatic is the program's, or the folder's when the program only has a stand-in. */
export type IconChoice = { kind: "automatic" } | { kind: "folder" } | { kind: "program" } | { kind: "picture"; file: string };

/** What there is to choose from, as addresses of pictures. */
export type Icons = Record<IconChoice["kind"], string | null>;

export interface CommandSettings {
  executable: string;
  arguments: string[];
  directory: string | null;
  timeoutSeconds: number;
}

export interface TrackedApp extends Draft {
  postUpdate?: CommandSettings | null;
  commandApproved?: boolean;
  id: string;
  icon: IconChoice;
  latest: string | null;
  /** When GitHub got it, like `2026-12-28T18:00:00Z`. */
  releasedAt: string | null;
  /** Seconds since 1970. `null` when it never was while the history was kept. */
  updatedAt: number | null;
  downloadSize: number | null;
  kind: Kind | null;
  /** The latest version is newer than the installed one, skipped or not. */
  hasUpdate: boolean;
  skipped: boolean;
  restorable: string | null;
  status: Status;
  checkProblem: string | null;
}

export interface Snapshot {
  suggestions: string[];
  apps: TrackedApp[];
  installing: Installing | null;
  settings: Settings;
  checking: boolean;
  /** Seconds since 1970. */
  checkedAt: number | null;
}

export interface ReleaseNotes {
  tag: string;
  date: string | null;
  body: string;
}

export interface DetectedFile {
  name: string;
  size: number;
  pattern: string;
  /** `null` when it can't be used. */
  kind: Kind | null;
}

/** What a pattern finds in one release. */
export interface PatternMatch {
  matching: string[];
  picked: string | null;
}

export interface Detected {
  repository: string;
  name: string;
  tag: string;
  files: DetectedFile[];
  tags: string[];
  preRelease: boolean;
}

export interface Inspected {
  programs: FoundProgram[];
  folders: string[];
  worthProtecting: string[];
  /** Only installers can update an app in a folder that isn't. */
  writable: boolean;
}

/** An update that ended. */
export interface HistoryEntry {
  command?: {
    problem: string | null;
    exitCode: number | null;
    stdout: string;
    stderr: string;
    stdoutTruncated: boolean;
    stderrTruncated: boolean;
  };
  /** Seconds since 1970. */
  at: number;
  /** `null` when the app isn't in the library anymore. */
  app: string | null;
  name: string;
  repository: string;
  from: string;
  to: string;
  outcome: { kind: "updated" } | { kind: "restored" } | { kind: "failed"; message: string; restoring: boolean };
}

export interface AppInfo {
  version: string;
  isDev: boolean;
  dataFolder: string;
  updatesItself: boolean;
}

export interface Notice {
  tone: "info" | "success" | "warning" | "error";
  title: string;
  message: string;
  app: string | null;
  onDesktop: boolean;
}
