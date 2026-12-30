import { useEffect, useState } from "react";
import { Button, Select } from "@fuzen/ui/react";
import { History } from "lucide-react";
import { api } from "../api";
import { count, day, version } from "../format";
import type { HistoryEntry, Snapshot, TrackedApp } from "../types";
import { LetterMark, Mark } from "./AppParts";

const ALL = "";
const AT_ONCE = 200;

const OUTCOMES: Record<HistoryEntry["outcome"]["kind"], string> = { updated: "Updated", restored: "Restored", failed: "Failed" };

const time = (seconds: number) => new Date(seconds * 1000).toLocaleTimeString([], { hour: "2-digit", minute: "2-digit" });

function Line({ entry, app }: { entry: HistoryEntry; app: TrackedApp | undefined }) {
  const { outcome, command } = entry;
  return (
    <div className="row">
      <div className="history-line">
        {app ? <Mark app={app} /> : <LetterMark name={entry.name} />}
        <span className="name">
          <b data-tooltip={app?.name ?? entry.name}>{app?.name ?? entry.name}</b>
          <span className="version">{version(entry.from)} → <span>{version(entry.to)}</span></span>
        </span>
        <span className="history-end">
          <small data-tone={outcome.kind}>{outcome.kind === "failed" && outcome.restoring ? "Restore Failed" : OUTCOMES[outcome.kind]}</small>
          <small>{time(entry.at)}</small>
        </span>
        {command ? (
          <details className="command-result">
            <summary>{command.problem ? "Post-Update Command Warning" : "Post-Update Command Succeeded"}{command.exitCode !== null ? ` · Exit code ${command.exitCode}` : ""}</summary>
            {command.problem ? <p>{command.problem}</p> : null}
            {command.stdout ? <><b>Standard Output{command.stdoutTruncated ? " (last 4 KiB)" : ""}</b><pre>{command.stdout}</pre></> : null}
            {command.stderr ? <><b>Standard Error{command.stderrTruncated ? " (last 4 KiB)" : ""}</b><pre>{command.stderr}</pre></> : null}
          </details>
        ) : null}
        {outcome.kind === "failed" ? <small className="history-reason">{outcome.message}</small> : null}
      </div>
    </div>
  );
}

export function HistoryView({ apps, snapshot, now, only, onOnly }: { apps: readonly TrackedApp[]; snapshot: Snapshot; now: number; only: string | null; onOnly: (app: string | null) => void }) {
  const [entries, setEntries] = useState<HistoryEntry[] | null>(null);
  const [shown, setShown] = useState(AT_ONCE);
  useEffect(() => {
    let current = true;
    void api.history().catch(() => []).then((found) => current && setEntries(found));
    return () => {
      current = false;
    };
  }, [snapshot]);

  if (entries === null) return null;
  const chosen = apps.find((app) => app.id === only);
  const matching = chosen ? entries.filter((entry) => entry.app === chosen.id) : entries;
  const days: { label: string; entries: HistoryEntry[] }[] = [];
  for (const entry of matching.slice(0, shown)) {
    const label = day(entry.at, now);
    if (days.at(-1)?.label === label) days.at(-1)!.entries.push(entry);
    else days.push({ label, entries: [entry] });
  }
  return (
    <>
      <div className="toolbar">
        <small aria-live="polite">{count(matching.length, "entry", "entries")}</small>
        <Select size="sm" ariaLabel="App" className="narrow" searchable={apps.length > 10} searchPlaceholder="Search Apps" value={chosen?.id ?? ALL} onChange={(id) => onOnly(id === ALL ? null : id)} options={[{ value: ALL, label: "All Apps" }, ...apps.map((app) => ({ value: app.id, label: app.name }))]} />
      </div>
      <main className="view">
        {matching.length === 0 ? (
          <div className="empty">
            <History size={26} aria-hidden="true" />
            <h2>No Updates Yet</h2>
            <small>{chosen ? `Updates of ${chosen.name} will be listed here.` : "Every update from now on will be listed here."}</small>
          </div>
        ) : (
          <div className="library">
            {days.map((group) => (
              <section className="library-group" key={group.label}>
                <h2 className="history-day">{group.label}</h2>
                <div className="rows">
                  {group.entries.map((entry, index) => <Line key={`${entry.at}-${index}`} entry={entry} app={apps.find((app) => app.id === entry.app)} />)}
                </div>
              </section>
            ))}
            {matching.length > shown ? <Button size="sm" onClick={() => setShown(shown + AT_ONCE)}>Show More</Button> : null}
          </div>
        )}
      </main>
    </>
  );
}
