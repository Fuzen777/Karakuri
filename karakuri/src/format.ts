import type { Group, Sort, Status, TrackedApp } from "./types";

export function megabytes(bytes: number): string {
  if (bytes >= 1e9) return `${(bytes / 1e9).toFixed(1)} GB`;
  return bytes >= 1e7 ? `${Math.round(bytes / 1e6)} MB` : `${(bytes / 1e6).toFixed(1)} MB`;
}

export const version = (tag: string) => tag.replace(/^v(?=\d)/i, "");

export const count = (amount: number, one: string, many = `${one}s`) => `${amount.toLocaleString("en-US")} ${amount === 1 ? one : many}`;

export function ago(seconds: number | null, now: number): string {
  if (seconds === null) return "Not checked yet";
  const minutes = Math.floor((now / 1000 - seconds) / 60);
  if (minutes < 1) return "Checked just now";
  if (minutes < 60) return `Checked ${minutes} min ago`;
  if (minutes < 48 * 60) return `Checked ${Math.floor(minutes / 60)} h ago`;
  return `Checked ${Math.floor(minutes / 60 / 24)} days ago`;
}

/** Today, Yesterday, or the date. */
export function day(seconds: number, now: number): string {
  const date = new Date(seconds * 1000);
  const daysAgo = (days: number) => {
    const other = new Date(now);
    other.setDate(other.getDate() - days);
    return other.toDateString() === date.toDateString();
  };
  if (daysAgo(0)) return "Today";
  if (daysAgo(1)) return "Yesterday";
  return date.toLocaleDateString("en-US", { month: "long", day: "numeric", year: "numeric" });
}

type WorkingOn = Omit<Extract<Status, { kind: "working" }>, "kind">;

export function stepText(name: string, status: WorkingOn, installing = false): string {
  switch (status.step) {
    case "waiting":
      return "Waiting for its turn";
    case "downloading":
      return status.total > 0 ? `Downloading ${megabytes(status.done)} of ${megabytes(status.total)}` : "Starting the download";
    case "resuming":
      return `Resuming, ${megabytes(status.done)} of ${megabytes(status.total)}`;
    case "unpacking":
      return "Checking and unpacking";
    case "closing":
      return `Closing ${name}`;
    case "replacing":
      if (installing) return "Putting it in its folder";
      return status.restoring ? "Putting the previous version back" : "Replacing files";
    case "postUpdate":
      return "Running the post-update command";
    case "installing":
      return "Its installer is running. If a window opens, follow it.";
  }
}

/** Downloading takes most of the time, so it gets most of the bar. `null` when there's no telling. */
export function progress(status: WorkingOn): number | null {
  const share = status.total > 0 ? status.done / status.total : 0;
  switch (status.step) {
    case "downloading":
    case "resuming":
      return share * 0.75;
    case "unpacking":
      return 0.75 + share * 0.15;
    case "replacing":
      return status.restoring ? share : 0.9 + share * 0.1;
    default:
      return null;
  }
}

/** While an update runs, the app stays with the others that have one. */
export function groupOf(app: TrackedApp): Group {
  if (app.status.kind === "review" || app.status.kind === "blocked" || app.status.kind === "failed") return "needsYou";
  return app.hasUpdate && !app.skipped ? "updates" : "current";
}

export const author = (app: TrackedApp) => app.repository.split("/")[0]!;

const byName = (left: TrackedApp, right: TrackedApp) => left.name.localeCompare(right.name);

/** The newest first. Where nothing is known goes last. */
const newest = <T extends string | number>(left: T | null, right: T | null) => (left === right ? 0 : left === null ? 1 : right === null || left > right ? -1 : 1);

const ORDERS: Record<Sort, (left: TrackedApp, right: TrackedApp) => number> = {
  name: byName,
  lastUpdated: (left, right) => newest(left.updatedAt, right.updatedAt),
  latestRelease: (left, right) => newest(left.releasedAt, right.releasedAt),
  author: (left, right) => author(left).toLowerCase().localeCompare(author(right).toLowerCase()),
};

export const sorted = (apps: readonly TrackedApp[], sort: Sort) => [...apps].sort((left, right) => ORDERS[sort](left, right) || byName(left, right));

/** Neighbors with the same author, together. */
export function byAuthor(apps: readonly TrackedApp[]): { author: string; apps: TrackedApp[] }[] {
  const groups: { author: string; apps: TrackedApp[] }[] = [];
  for (const app of sorted(apps, "author")) {
    const last = groups.at(-1);
    if (last?.author.toLowerCase() === author(app).toLowerCase()) last.apps.push(app);
    else groups.push({ author: author(app), apps: [app] });
  }
  return groups;
}

export const isBusy = (status: Status) => status.kind === "working" || status.kind === "review" || status.kind === "blocked";

/** Until files start moving or its installer runs, an update can still be cancelled. */
export const canCancel = (status: Status) => status.kind === "working" && status.step !== "replacing" && status.step !== "postUpdate" && status.step !== "installing";
