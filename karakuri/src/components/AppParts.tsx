import { useEffect, useState, type ReactNode } from "react";
import { Button } from "@fuzen/ui/react";
import { Check } from "lucide-react";
import { api } from "../api";
import { canCancel, progress, stepText, version } from "../format";
import type { TrackedApp } from "../types";

export interface AppActions {
  update: (app: TrackedApp) => void;
  review: (app: TrackedApp) => void;
  notes: (app: TrackedApp) => void;
  launch: (app: TrackedApp) => void;
  restore: (app: TrackedApp) => void;
  menu: (event: React.MouseEvent, app: TrackedApp) => void;
}

const icons = new Map<string, Promise<string | null>>();

/** Asked for once per choice, program and version. */
function useIcon(app: TrackedApp): string | null {
  const key = `${app.id}|${app.folder}|${app.program}|${app.installed}|${JSON.stringify(app.icon)}`;
  const [icon, setIcon] = useState<string | null>(null);
  useEffect(() => {
    let current = true;
    if (!icons.has(key)) icons.set(key, api.icon(app.id).catch(() => null));
    void icons.get(key)!.then((found) => current && setIcon(found));
    return () => {
      current = false;
    };
  }, [key, app.id]);
  return icon;
}

function hue(name: string): number {
  return [...name].reduce((sum, letter) => (sum * 31 + letter.charCodeAt(0)) % 360, 7);
}

export const LetterMark = ({ name }: { name: string }) => (
  <span className="mark" data-letter style={{ background: `hsl(${hue(name)} 45% 34%)` }} aria-hidden="true">
    {name[0]?.toUpperCase()}
  </span>
);

export function Mark({ app }: { app: TrackedApp }) {
  const icon = useIcon(app);
  return icon ? <img className="mark" src={icon} alt="" draggable={false} /> : <LetterMark name={app.name} />;
}

/** The icon filling a tile, over a blurred copy of itself. */
export function Cover({ app }: { app: TrackedApp }) {
  const icon = useIcon(app);
  return icon ? (
    <span className="tile-cover" aria-hidden="true">
      <img className="tile-glow" src={icon} alt="" draggable={false} />
      <img className="tile-icon" src={icon} alt="" draggable={false} />
    </span>
  ) : (
    <span className="tile-cover" style={{ background: `hsl(${hue(app.name)} 45% 34%)` }} aria-hidden="true">
      {app.name[0]?.toUpperCase()}
    </span>
  );
}

export function Name({ app }: { app: TrackedApp }) {
  return (
    <span className="name">
      <b data-tooltip={app.name}>{app.name}</b>
      <small data-tooltip={app.repository}>{app.repository}</small>
    </span>
  );
}

export function Version({ app }: { app: TrackedApp }) {
  if (app.status.kind === "current" || app.status.kind === "done" || !app.latest) {
    return (
      <span className="version">
        {app.checkProblem || !app.latest ? null : <Check size={12} aria-hidden="true" />}
        {version(app.installed)}
        {app.skipped && app.latest ? <small>· {version(app.latest)} Skipped</small> : null}
      </span>
    );
  }
  return (
    <span className="version">
      {version(app.installed)} → <b>{version(app.latest)}</b>
    </span>
  );
}

export function Notice({ tone, title, children, detail, actions }: { tone: "neutral" | "success" | "warning" | "error"; title: string; children?: ReactNode; detail?: string; actions?: ReactNode }) {
  return (
    <div className="notice" data-tone={tone} role={tone === "error" ? "alert" : "status"}>
      <b>{title}</b>
      {children ? <p>{children}</p> : null}
      {detail ? <pre>{detail}</pre> : null}
      {actions ? <div className="actions">{actions}</div> : null}
    </div>
  );
}

export function ProgressBar({ value, label }: { value: number | null; label: string }) {
  return (
    <div className="progress" role="progressbar" aria-label={label} aria-valuemin={0} aria-valuemax={100} aria-valuenow={value === null ? undefined : Math.round(value * 100)}>
      <span data-unknown={value === null || undefined} style={value === null ? undefined : { transform: `scaleX(${value})` }} />
    </div>
  );
}

/** What is going on with an app, when something is. */
export function StatusBlock({ app, actions }: { app: TrackedApp; actions: AppActions }) {
  const { status } = app;
  switch (status.kind) {
    case "working":
      return (
        <div className="working">
          <ProgressBar value={progress(status)} label={`Updating ${app.name}`} />
          <small>{stepText(app.name, status)}</small>
        </div>
      );
    case "blocked":
      return (
        <Notice
          tone="warning"
          title={`${app.name} Is Still Open`}
          actions={
            <>
              <Button size="sm" variant="ghost" onClick={() => void api.cancel(app.id)}>Not Now</Button>
              <Button size="sm" className="fix" onClick={() => void api.askToCloseAgain(app.id)}>Ask Again</Button>
            </>
          }
        >
          It was asked to close but is still running, maybe to finish saving. The update goes on by itself once it closes, and nothing has been replaced yet.
        </Notice>
      );
    case "failed":
      return (
        <Notice
          tone="error"
          title={status.interrupted ? "Update Interrupted" : status.restoring ? `Couldn't Restore ${app.name}` : `Couldn't Update ${app.name}`}
          detail={status.detail}
          actions={
            <>
              <Button size="sm" variant="ghost" onClick={() => void api.cancel(app.id)}>Dismiss</Button>
              <Button size="sm" className="fix" onClick={() => (status.restoring ? void api.restore(app.id) : actions.update(app))}>Try Again</Button>
            </>
          }
        >
          {status.message}
        </Notice>
      );
    case "done":
      return (
        <Notice
          tone="success"
          title={`${app.name} Is Now ${version(status.to)}`}
          actions={
            <>
              {app.restorable && !status.restored ? <Button size="sm" onClick={() => actions.restore(app)}>Restore {version(app.restorable)}…</Button> : null}
              <Button size="sm" variant="ghost" onClick={() => void api.cancel(app.id)}>Dismiss</Button>
            </>
          }
        >
          {status.restored ? `Version ${version(status.from)} won't be offered again, unless you choose Stop Skipping.` : app.restorable ? `Version ${version(status.from)} is kept in case you need to go back.` : "Its own installer did the update, so the old version isn't kept."}
        </Notice>
      );
    default:
      return app.checkProblem ? <small className="problem">{app.checkProblem}</small> : null;
  }
}

export function UpdateAction({ app, actions, size = "sm" }: { app: TrackedApp; actions: AppActions; size?: "sm" | "md" }) {
  if (app.status.kind === "update") {
    return <Button size={size} variant={size === "md" ? "primary" : "secondary"} onClick={() => actions.update(app)}>Update</Button>;
  }
  if (app.status.kind === "review") {
    return <Button size={size} variant="primary" onClick={() => actions.review(app)}>Review…</Button>;
  }
  if (canCancel(app.status)) {
    return <Button size={size} variant="ghost" onClick={() => void api.cancel(app.id)}>Cancel</Button>;
  }
  return null;
}
