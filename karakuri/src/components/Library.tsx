import { useId, useState, type ReactNode } from "react";
import { Button } from "@fuzen/ui/react";
import { ChevronDown, Download, Ellipsis, FolderSearch, PackageOpen, Plus, ScrollText } from "lucide-react";
import { byAuthor, groupOf, isBusy, progress, sorted, version } from "../format";
import type { Group, Sort, Status, TrackedApp, View } from "../types";
import { Cover, Mark, Name, StatusBlock, UpdateAction, Version, type AppActions } from "./AppParts";
import { Notes } from "./Notes";

interface ViewProps {
  apps: readonly TrackedApp[];
  actions: AppActions;
}

const STATE_LABELS: Record<Status["kind"], string> = {
  current: "Up to Date",
  update: "Update Available",
  working: "Updating",
  review: "Ready to Review",
  blocked: "Still Open",
  failed: "Update Failed",
  done: "Updated",
};

/** Double-clicking an app starts it, except on its buttons and messages. */
function launches(app: TrackedApp, actions: AppActions) {
  return (event: React.MouseEvent) => {
    if (!isBusy(app.status) && !(event.target as Element).closest("button, a, .notice")) actions.launch(app);
  };
}

const MoreButton = ({ app, actions }: { app: TrackedApp; actions: AppActions }) => (
  <Button size="sm" variant="ghost" className="square" icon={<Ellipsis size={14} />} tooltip="More Actions" aria-label="More Actions" aria-haspopup="menu" onClick={(event) => actions.menu(event, app)} />
);

function ListView({ apps, actions }: ViewProps) {
  const [open, setOpen] = useState<string | null>(null);
  return (
    <div className="rows">
      {apps.map((app) => {
        const expanded = open === app.id;
        const extra = isBusy(app.status) || app.status.kind === "failed" || app.status.kind === "done" || app.checkProblem;
        return (
          <div className="row" key={app.id} onContextMenu={(event) => actions.menu(event, app)}>
            <div className="row-main" onDoubleClick={launches(app, actions)}>
              <Mark app={app} />
              <Name app={app} />
              <Version app={app} />
              <span className="actions">
                <UpdateAction app={app} actions={actions} />
                <Button size="sm" variant="ghost" className="square" icon={<ScrollText size={14} />} tooltip="Release Notes" aria-label="Release Notes" aria-expanded={expanded} onClick={() => setOpen(expanded ? null : app.id)} />
                <MoreButton app={app} actions={actions} />
              </span>
            </div>
            {extra && app.status.kind !== "review" ? <div className="row-extra"><StatusBlock app={app} actions={actions} /></div> : null}
            {expanded ? <div className="row-extra"><Notes app={app} /></div> : null}
          </div>
        );
      })}
    </div>
  );
}

function NotesButton({ app, actions }: { app: TrackedApp; actions: AppActions }) {
  return <Button size="sm" variant="ghost" className="square" icon={<ScrollText size={14} />} tooltip="Release Notes" aria-label="Release Notes" onClick={() => actions.notes(app)} />;
}

function CardView({ apps, actions }: ViewProps) {
  return (
    <div className="cards">
      {apps.map((app) => (
        <div className="card" key={app.id} onDoubleClick={launches(app, actions)} onContextMenu={(event) => actions.menu(event, app)}>
          <div className="card-head">
            <Mark app={app} />
            <Name app={app} />
          </div>
          <Version app={app} />
          <StatusBlock app={app} actions={actions} />
          <span className="actions">
            <MoreButton app={app} actions={actions} />
            <NotesButton app={app} actions={actions} />
            <UpdateAction app={app} actions={actions} />
          </span>
        </div>
      ))}
    </div>
  );
}

function Tile({ app, actions }: { app: TrackedApp; actions: AppActions }) {
  const { status } = app;
  const shownAsText = status.kind === "blocked" || status.kind === "failed" || status.kind === "review" || status.kind === "done";
  const label = status.kind === "failed" && status.interrupted ? "Update Interrupted" : STATE_LABELS[status.kind];
  const needsYou = groupOf(app) === "needsYou";
  const launch = () => { if (!isBusy(status)) actions.launch(app); };
  const share = status.kind === "working" ? progress(status) : null;
  return (
    <div className="tile" onContextMenu={(event) => actions.menu(event, app)}>
      <button type="button" className="tile-open" data-tooltip={app.name} aria-label={`${app.name}, ${label}`} onClick={(event) => {
        if (status.kind === "review") actions.review(app);
        else if (needsYou) actions.notes(app);
        // From the keyboard, where there is no double click.
        else if (event.detail === 0) launch();
      }} onDoubleClick={needsYou ? undefined : launch}>
        <Cover app={app} />
        <span className="tile-text">
          <b>{app.name}</b>
          {shownAsText ? <small data-tone={status.kind}>{label}</small> : <Version app={app} />}
        </span>
      </button>
      <span className="tile-notes">
        <NotesButton app={app} actions={actions} />
      </span>
      {status.kind === "update" && app.latest ? (
        <span className="tile-action">
          <Button size="sm" variant="primary" className="square" icon={<Download size={13} />} tooltip={`Update to ${version(app.latest)}`} aria-label={`Update ${app.name} to ${version(app.latest)}`} onClick={() => actions.update(app)} />
        </span>
      ) : null}
      {status.kind === "working" ? (
        <span className="tile-progress">
          <span data-unknown={share === null || undefined} style={share === null ? undefined : { transform: `scaleX(${share})` }} />
        </span>
      ) : null}
    </div>
  );
}

const TileView = ({ apps, actions }: ViewProps) => (
  <div className="tiles">
    {apps.map((app) => <Tile key={app.id} app={app} actions={actions} />)}
  </div>
);

const GROUPS: readonly { id: Group; label: string }[] = [
  { id: "needsYou", label: "Needs You" },
  { id: "updates", label: "Updates Available" },
  { id: "current", label: "Up to Date" },
];

function Section({ label, count, open, onToggle, children }: { label: string; count: number; open: boolean; onToggle: () => void; children: ReactNode }) {
  const id = useId();
  return (
    <section className="library-group">
      <h2>
        <button type="button" aria-expanded={open} aria-controls={open ? id : undefined} onClick={onToggle}>
          <ChevronDown size={14} aria-hidden="true" />
          {label}
          <span className="count">{count}</span>
        </button>
      </h2>
      {open ? <div id={id}>{children}</div> : null}
    </section>
  );
}

interface SuggestionsProps {
  suggestions: string[];
  onSetup: (queue: string[]) => void;
  onDismiss: (names: string[]) => void;
}

function Suggestions({ suggestions, onSetup, onDismiss }: SuggestionsProps) {
  const [checked, setChecked] = useState<string[]>([]);
  const selected = suggestions.filter((name) => checked.includes(name));
  const dismiss = (names: string[]) => {
    setChecked(checked.filter((name) => !names.includes(name)));
    onDismiss(names);
  };
  return (
    <div className="rows">
      {suggestions.map((name) => (
        <div className="row suggestion" key={name}>
          <label>
            <input type="checkbox" checked={selected.includes(name)} onChange={(event) => setChecked(event.target.checked ? [...selected, name] : selected.filter((item) => item !== name))} />
            <span className="name"><b data-tooltip={name}>{name}</b></span>
          </label>
          <Button size="sm" variant="ghost" aria-label={`Dismiss ${name}`} onClick={() => dismiss([name])}>Dismiss</Button>
          <Button size="sm" aria-label={`Add ${name}`} onClick={() => onSetup([name])}>Add…</Button>
        </div>
      ))}
      {suggestions.length > 1 ? (
        <div className="row suggestion">
          <Button size="sm" variant="ghost" onClick={() => dismiss(suggestions)}>Dismiss All</Button>
          <span className="spacer" />
          {selected.length ? <>
            <Button size="sm" variant="ghost" onClick={() => dismiss(selected)}>Dismiss Selected</Button>
            <Button size="sm" onClick={() => onSetup(selected)}>Add Selected ({selected.length})…</Button>
          </> : null}
        </div>
      ) : null}
    </div>
  );
}

interface LibraryProps extends ViewProps, SuggestionsProps {
  view: View;
  sort: Sort;
  collapsed: readonly Group[];
  onCollapse: (collapsed: Group[]) => void;
  onAdd: () => void;
  onFind: () => void;
}

export function Library({ view, sort, apps, actions, collapsed, onCollapse, onAdd, onFind, suggestions, onSetup, onDismiss }: LibraryProps) {
  const toggle = (id: Group) => onCollapse(collapsed.includes(id) ? collapsed.filter((other) => other !== id) : [...collapsed, id]);
  const Shown = { list: ListView, cards: CardView, tiles: TileView }[view];
  return (
    <div className="library">
      {suggestions.length > 0 ? (
        <Section label="Pending" count={suggestions.length} open={!collapsed.includes("pending")} onToggle={() => toggle("pending")}>
          <Suggestions suggestions={suggestions} onSetup={onSetup} onDismiss={onDismiss} />
        </Section>
      ) : null}
      {apps.length === 0 ? (
        <div className="empty">
          <PackageOpen size={26} aria-hidden="true" />
          <h2>No Apps Yet</h2>
          <small>Add an app from its GitHub page, and its updates will show up here.</small>
          <div className="empty-actions">
            <Button size="sm" icon={<FolderSearch size={14} />} onClick={onFind}>Find Apps in a Folder…</Button>
            <Button size="sm" variant="primary" icon={<Plus size={14} />} onClick={onAdd}>Add App…</Button>
          </div>
        </div>
      ) : null}
      {GROUPS.map(({ id, label }) => {
        const members = apps.filter((app) => groupOf(app) === id);
        if (members.length === 0) return null;
        const open = !collapsed.includes(id);
        return (
          <Section key={id} label={label} count={members.length} open={open} onToggle={() => toggle(id)}>
            {sort === "author" ? (
              <div className="authors">
                {byAuthor(members).map((group) => (
                  <section key={group.author}>
                    <h3>{group.author}</h3>
                    <Shown apps={group.apps} actions={actions} />
                  </section>
                ))}
              </div>
            ) : (
              <Shown apps={sorted(members, sort)} actions={actions} />
            )}
          </Section>
        );
      })}
    </div>
  );
}
