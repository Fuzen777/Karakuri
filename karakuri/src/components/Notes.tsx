import { useEffect, useState } from "react";
import { Button, ReleaseBody } from "@fuzen/ui/react";
import { api } from "../api";
import { version } from "../format";
import { convertNotes } from "../notes";
import type { ReleaseNotes, TrackedApp } from "../types";
import { StatusBlock, UpdateAction, Version, type AppActions } from "./AppParts";
import { Dialog } from "./Dialog";

/** The notes of every version an update brings, newest first. */
export function Notes({ app }: { app: TrackedApp }) {
  const [notes, setNotes] = useState<ReleaseNotes[] | null>(null);
  const [problem, setProblem] = useState<string | null>(null);
  const [tries, setTries] = useState(0);
  useEffect(() => {
    let current = true;
    api.notes(app.id).then(
      (found) => {
        if (!current) return;
        setProblem(null);
        setNotes(found);
      },
      (error: unknown) => current && setProblem(String(error)),
    );
    return () => {
      current = false;
    };
  }, [app.id, app.installed, app.latest, tries]);

  if (problem !== null) {
    return (
      <div className="notes-problem" role="alert">
        <small className="error">Couldn't get the release notes. {problem}</small>
        <Button onClick={() => setTries(tries + 1)}>Try Again</Button>
      </div>
    );
  }
  if (notes === null) return <small className="notes-wait">Getting the release notes…</small>;
  if (notes.length === 0) return <small>Version {version(app.installed)} isn't among this app's latest releases on GitHub.</small>;
  return (
    <div className="notes">
      {notes.map((release) => {
        const converted = convertNotes(release);
        const isEmpty = converted.groups.length === 0 && converted.intro.length === 0;
        return (
          <section key={release.tag}>
            <h3>
              What's New in {version(release.tag)}
              {converted.date ? <small>{converted.date}</small> : null}
            </h3>
            {isEmpty ? <small>This version came without notes.</small> : <ReleaseBody release={converted} animate={false} onOpenExternal={(url) => void api.openLink(url)} />}
          </section>
        );
      })}
    </div>
  );
}

export function NotesDialog({ app, actions, onClose }: { app: TrackedApp; actions: AppActions; onClose: () => void }) {
  return (
    <Dialog
      wide
      title={app.name}
      subtitle={<Version app={app} />}
      onClose={onClose}
      footer={
        <>
          <Button size="md" variant="ghost" onClick={() => void api.openPage(app.id)}>Open on GitHub</Button>
          <span className="spacer" />
          <Button size="md" variant="ghost" autoFocus onClick={onClose}>Close</Button>
          <UpdateAction app={app} actions={actions} size="md" />
        </>
      }
    >
      <StatusBlock app={app} actions={actions} />
      <Notes app={app} />
    </Dialog>
  );
}
