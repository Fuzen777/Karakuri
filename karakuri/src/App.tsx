import { useCallback, useEffect, useEffectEvent, useMemo, useState, useSyncExternalStore } from "react";
import { isWindowsDark, watchWindowsDark, whenThemeRevealCovers } from "@fuzen/ui/core";
import { Button, NotificationBell, NotificationHistoryDrawer, SegmentedControl, Select, useContextMenu, useToast, type ReactContextMenuEntry } from "@fuzen/ui/react";
import { adoptBackdropChoice, setBackdrop, ThemeButton, TitleBar, useBackdropChoice, watchOpenedNotifications } from "@fuzen/ui/tauri/react";
import { ArrowLeft, ExternalLink, FolderOpen, FolderSearch, History, Image, Pencil, Play, Plus, RefreshCw, RotateCcw, ScrollText, Settings as SettingsIcon, SkipForward, Sparkles, Trash2 } from "lucide-react";
import { api, inDesktopApp } from "./api";
import { AddDialog, EditDialog } from "./components/AppForm";
import type { AppActions } from "./components/AppParts";
import { Dialog } from "./components/Dialog";
import { IconDialog } from "./components/IconDialog";
import { Library } from "./components/Library";
import { NotesDialog } from "./components/Notes";
import { FindDialog } from "./components/FindDialog";
import { HistoryView } from "./components/HistoryView";
import { ReviewDialog } from "./components/ReviewDialog";
import { SettingsView } from "./components/SettingsView";
import { ago, count, isBusy, version } from "./format";
import { SELF, useSelfUpdate } from "./selfUpdate";
import type { AppInfo, Settings, Snapshot, Sort, UpdateType, View } from "./types";

const TITLE_BAR_HEIGHT = 44;
const VIEWS: readonly { value: View; label: string }[] = [
  { value: "list", label: "List" },
  { value: "cards", label: "Cards" },
  { value: "tiles", label: "Tiles" },
];

const SORTS: readonly { value: Sort; label: string }[] = [
  { value: "name", label: "Name" },
  { value: "lastUpdated", label: "Last Updated" },
  { value: "latestRelease", label: "Latest Release" },
  { value: "author", label: "Author" },
];

/** `app` narrows the history down to one app. */
type Place = { kind: "library" | "settings" } | { kind: "history"; app: string | null };
const LIBRARY: Place = { kind: "library" };

type Open = { kind: "add"; queue?: string[] } | { kind: "find" } | { kind: "edit" | "icon" | "notes" | "review" | "remove" | "restore"; id: string } | null;

function useSnapshot() {
  const [snapshot, setSnapshot] = useState<Snapshot | null>(null);
  const [problem, setProblem] = useState<string | null>(null);
  const [now, setNow] = useState(Date.now);
  useEffect(() => {
    // Changes come in bursts while downloading: one answer at a time, and always one more after the last change.
    let asking = false;
    let again = false;
    let mounted = true;
    const refresh = async () => {
      if (asking) {
        again = true;
        return;
      }
      asking = true;
      do {
        again = false;
        try {
          const latest = await api.snapshot();
          if (mounted) setSnapshot(latest);
        } catch (error) {
          if (mounted) setProblem(String(error));
        }
        if (mounted) setNow(Date.now());
      } while (again && mounted);
      asking = false;
    };
    const stop = api.onChanged(() => void refresh());
    void refresh();
    const clock = window.setInterval(() => setNow(Date.now()), 30_000);
    return () => {
      mounted = false;
      stop();
      window.clearInterval(clock);
    };
  }, []);
  return { snapshot, problem, now };
}

export function App() {
  const { snapshot, problem, now } = useSnapshot();
  const [info, setInfo] = useState<AppInfo | null>(null);
  const [chosen, setOpen] = useState<Open>(null);
  const [place, setPlace] = useState<Place>(LIBRARY);
  const inSettings = place.kind === "settings";
  const [historyOpen, setHistoryOpen] = useState(false);
  const toast = useToast();
  const { openContextMenu } = useContextMenu();
  const { show, store } = toast;
  const settings = snapshot?.settings;

  useEffect(() => {
    void api.appInfo().then(setInfo).catch(() => {});
  }, []);

  useEffect(() => {
    if (!settings) return;
    document.documentElement.dataset.theme = settings.theme;
  }, [settings]);

  const theme = settings?.theme;
  useEffect(() => {
    if (!theme || theme === "auto") return;
    let isCurrent = true;
    void whenThemeRevealCovers().then(() => (isCurrent ? api.showTheme(theme) : undefined)).catch(() => {});
    return () => {
      isCurrent = false;
    };
  }, [theme]);

  const windowsDark = useSyncExternalStore(watchWindowsDark, isWindowsDark);
  const isDark = theme === "dark" || (theme !== "light" && windowsDark);
  const [transparency, saveTransparency] = useBackdropChoice(isDark ? "dark" : "light");
  const isLoaded = settings !== undefined;
  const adoptOlderChoice = useEffectEvent(() => {
    if (settings) adoptBackdropChoice({ backdrop: settings.backdrop, strength: settings.backdropStrength });
  });
  useEffect(() => {
    if (isLoaded) adoptOlderChoice();
  }, [isLoaded]);
  useEffect(() => {
    if (isLoaded) void setBackdrop(transparency.backdrop, transparency.strength);
  }, [isLoaded, transparency]);

  useEffect(
    () =>
      api.onNotice((notice) => {
        const openId = notice.app?.startsWith("open:") ? notice.app.slice(5) : null;
        const input = {
          tone: notice.tone, title: notice.title, message: notice.message,
          target: notice.app ? { id: notice.app, label: openId ? "Open App" : notice.app === SELF ? "Settings" : "Library" } : undefined,
          action: openId ? { label: "Open App", onClick: () => api.openApp(openId) } : undefined,
        };
        // Already shown on the desktop: only kept in the history.
        show(notice.onDesktop ? { ...input, ttlMs: 1 } : input, notice.onDesktop ? "desktop" : "in-app");
      }),
    [show, store],
  );

  const attempt = useCallback(
    async (title: string, work: Promise<unknown>) => {
      try {
        await work;
      } catch (error) {
        show({ tone: "error", title, message: String(error), ttlMs: null });
      }
    },
    [show],
  );

  const apps = useMemo(() => [...(snapshot?.apps ?? [])].sort((left, right) => left.name.localeCompare(right.name)), [snapshot]);
  const find = (id: string) => apps.find((app) => app.id === id);

  const saveSettings = (part: Partial<Settings>) => (settings ? attempt("Couldn't Save Settings", api.saveSettings({ ...settings, ...part })) : Promise.resolve());
  const self = useSelfUpdate(info, snapshot, saveSettings);

  // A review opens by itself, until it's closed. Starting the update again brings it back.
  const [closedReviews, setClosedReviews] = useState<readonly string[]>([]);
  const waitingForReview = apps.find((app) => app.status.kind === "review" && !closedReviews.includes(app.id));
  const isFree = !self.isOpen && (chosen === null || (chosen.kind === "notes" && chosen.id === waitingForReview?.id));
  const open: Open = waitingForReview && isFree ? { kind: "review", id: waitingForReview.id } : chosen;
  const close = () => {
    if (open?.kind === "review") setClosedReviews([...closedReviews.filter((id) => id !== open.id), open.id]);
    setOpen(null);
  };
  const update = (id: string, name: string, once?: UpdateType) => {
    setClosedReviews(closedReviews.filter((other) => other !== id));
    void attempt(`Couldn't Update ${name}`, api.update(id, once));
  };

  const goTo = useCallback((id: string | undefined) => {
    if (id?.startsWith("open:")) {
      setHistoryOpen(false);
      void attempt("Couldn't Open the App", api.openApp(id.slice(5)));
      return;
    }
    if (id === SELF) {
      setPlace({ kind: "settings" });
      setHistoryOpen(false);
      return;
    }
    setPlace(LIBRARY);
    setHistoryOpen(false);
    if (id) setOpen({ kind: "review", id });
  }, [attempt]);
  useEffect(() => (inDesktopApp ? watchOpenedNotifications((target) => goTo(target?.id)) : undefined), [goTo]);

  if (!snapshot || !settings) {
    return (
      <div className="window">
        <TitleBar height={TITLE_BAR_HEIGHT} left={<span className="app-name">Karakuri</span>} />
        {problem ? <div className="view"><p className="error" role="alert">{problem}</p></div> : null}
      </div>
    );
  }

  const queue = open?.kind === "add" ? open.queue : undefined;
  const nextSuggestion = () => {
    const remaining = queue?.slice(1).filter((name) => snapshot.suggestions.includes(name));
    // A save can finish after the user cancelled the sequence.
    setOpen((current) => current !== open ? current : remaining?.length ? { kind: "add", queue: remaining } : null);
  };

  const devPill = info?.isDev ? <span className="fui-dev-pill">Dev</span> : null;

  const actions: AppActions = {
    update: (app) => update(app.id, app.name),
    review: (app) => setOpen({ kind: "review", id: app.id }),
    notes: (app) => setOpen({ kind: "notes", id: app.id }),
    launch: (app) => void attempt("Couldn't Open the App", api.openApp(app.id)),
    restore: (app) => setOpen({ kind: "restore", id: app.id }),
    menu: (event, app) => {
      event.preventDefault();
      const busy = isBusy(app.status);
      const latest = app.latest ? version(app.latest) : "";
      const offered = app.status.kind === "update";
      const entries: ReactContextMenuEntry[] = [
        { id: "open", label: "Open App", icon: <Play size={14} />, disabled: busy, onSelect: () => actions.launch(app) },
        { id: "folder", label: "Show in Folder", icon: <FolderOpen size={14} />, onSelect: () => void attempt("Couldn't Open the Folder", api.openFolder(app.id)) },
        { id: "page", label: "Open on GitHub", icon: <ExternalLink size={14} />, onSelect: () => void attempt("Couldn't Open GitHub", api.openPage(app.id)) },
        { id: "notes", label: "Release Notes", icon: <ScrollText size={14} />, onSelect: () => actions.notes(app) },
        { id: "history", label: "Update History", icon: <History size={14} />, onSelect: () => setPlace({ kind: "history", app: app.id }) },
        { type: "separator" },
        ...(offered ? [
          ...(app.kind && app.kind !== "archive" ? [] : [{ id: "clean", label: `Update as ${(app.updateType ?? settings.defaultUpdateType) === "clean" ? "Merge" : "Clean"} Once…`, icon: <Sparkles size={14} />, onSelect: () => update(app.id, app.name, (app.updateType ?? settings.defaultUpdateType) === "clean" ? "merge" : "clean") }]),
          { id: "skip", label: `Skip ${latest}`, icon: <SkipForward size={14} />, onSelect: () => void attempt("Couldn't Skip This Version", api.skipVersion(app.id, true)) },
        ] : []),
        ...(app.skipped ? [{ id: "unskip", label: `Stop Skipping ${latest}`, icon: <SkipForward size={14} />, disabled: busy, onSelect: () => void attempt("Couldn't Change This", api.skipVersion(app.id, false)) }] : []),
        ...(app.restorable ? [{ id: "restore", label: `Restore ${version(app.restorable)}…`, icon: <RotateCcw size={14} />, disabled: busy, onSelect: () => setOpen({ kind: "restore", id: app.id }) }] : []),
        { id: "edit", label: "Edit…", icon: <Pencil size={14} />, disabled: busy, onSelect: () => setOpen({ kind: "edit", id: app.id }) },
        { id: "icon", label: "Change Icon…", icon: <Image size={14} />, onSelect: () => setOpen({ kind: "icon", id: app.id }) },
        { type: "separator" },
        { id: "remove", label: "Remove from Library…", icon: <Trash2 size={14} />, danger: true, disabled: busy, onSelect: () => setOpen({ kind: "remove", id: app.id }) },
      ];
      openContextMenu(event, entries, { ariaLabel: `Actions for ${app.name}` });
    },
  };

  const waiting = apps.filter((app) => app.status.kind === "update").length;
  const summary = waiting > 0 ? `${count(waiting, "update")} available` : apps.some((app) => app.checkProblem) ? "Some apps couldn't be checked" : apps.some((app) => app.status.kind !== "current" && app.status.kind !== "done") ? "Updating" : "Everything is up to date";
  const shown = open && "id" in open ? find(open.id) : undefined;

  return (
    <div className="window">
      <TitleBar
        height={TITLE_BAR_HEIGHT}
        left={
          place.kind !== "library" ? (
            <><Button size="sm" variant="ghost" icon={<ArrowLeft size={14} />} onClick={() => setPlace(LIBRARY)}>Library</Button>{devPill}</>
          ) : (
            <span className="app-name"><img src={info?.isDev ? "/icon-dev.svg" : "/favicon.svg"} alt="" draggable={false} />Karakuri{devPill}</span>
          )
        }
        right={
          <>
            {self.button}
            <NotificationBell unreadCount={toast.unreadCount} open={historyOpen} onClick={() => setHistoryOpen(!historyOpen)} />
            <Button size="sm" variant="ghost" className="square" active={inSettings} icon={<SettingsIcon size={15} />} tooltip="Settings" aria-label="Settings" onClick={() => setPlace(inSettings ? LIBRARY : { kind: "settings" })} />
            <ThemeButton theme={settings.theme} onChange={(theme) => saveSettings({ theme })} />
          </>
        }
      />
      {inSettings ? (
        <main className="view"><SettingsView settings={settings} transparency={transparency} onTransparency={saveTransparency} info={info} about={self.card} onChange={(part) => void saveSettings(part)} /></main>
      ) : place.kind === "history" ? (
        <HistoryView apps={apps} snapshot={snapshot} now={now} only={place.app} onOnly={(app) => setPlace({ kind: "history", app })} />
      ) : (
        <>
          <div className="toolbar">
            <small aria-live="polite">{apps.length === 0 ? "No apps yet" : `${summary} · ${snapshot.checking ? "Checking" : ago(snapshot.checkedAt, now)}`}</small>
            {apps.length > 0 ? (
              <>
                <Select size="sm" ariaLabel="Sort By" tooltip="Sort By" className="sort" value={settings.sort} onChange={(sort) => void saveSettings({ sort })} options={SORTS} />
                <SegmentedControl size="sm" ariaLabel="View" value={settings.view} onChange={(view) => void saveSettings({ view })} options={VIEWS} />
                <Button size="sm" variant="ghost" className="square" icon={<RefreshCw size={14} />} loading={snapshot.checking} tooltip="Check for Updates" aria-label="Check for Updates" onClick={() => void api.check()} />
                <Button size="sm" variant="ghost" className="square" icon={<History size={14} />} tooltip="Update History" aria-label="Update History" onClick={() => setPlace({ kind: "history", app: null })} />
                <Button size="sm" variant="ghost" className="square" icon={<FolderSearch size={14} />} tooltip="Find Apps in a Folder" aria-label="Find Apps in a Folder" onClick={() => setOpen({ kind: "find" })} />
                <Button size="sm" icon={<Plus size={14} />} onClick={() => setOpen({ kind: "add" })}>Add App…</Button>
              </>
            ) : null}
            {waiting > 1 ? <Button size="sm" variant="primary" onClick={() => { setClosedReviews([]); void api.updateAll(); }}>Update All</Button> : null}
          </div>
          <main className="view"><Library suggestions={snapshot.suggestions} onSetup={(queue) => setOpen({ kind: "add", queue })} onDismiss={(names) => void attempt("Couldn't Dismiss Suggestions", api.dismissSuggestions(names))} view={settings.view} sort={settings.sort} apps={apps} actions={actions} collapsed={settings.collapsedGroups} onCollapse={(collapsedGroups) => void saveSettings({ collapsedGroups })} onAdd={() => setOpen({ kind: "add" })} onFind={() => setOpen({ kind: "find" })} /></main>
        </>
      )}

      {open?.kind === "add" ? <AddDialog key={queue?.[0]} repository={queue?.[0]} onAdded={nextSuggestion} settings={settings} installing={snapshot.installing} onSettings={(part) => void saveSettings(part)} onOpen={(id) => void attempt("Couldn't Open the App", api.openApp(id))} onClose={close} /> : null}
      {open?.kind === "find" ? <FindDialog start={settings.appsFolder} onAdded={(names) => show({ tone: "success", title: `Added ${names.length === 1 ? names[0] : count(names.length, "App")}`, message: names.length === 1 ? undefined : names.join(", ") })} onClose={close} /> : null}
      {open?.kind === "edit" && shown ? <EditDialog app={shown} standard={settings.defaultUpdateType} onClose={close} /> : null}
      {open?.kind === "icon" && shown ? <IconDialog app={shown} onClose={close} /> : null}
      {open?.kind === "review" && shown?.status.kind === "review" ? <ReviewDialog app={shown} review={shown.status.review} onClose={close} /> : null}
      {shown && (open?.kind === "notes" || (open?.kind === "review" && shown.status.kind !== "review")) ? <NotesDialog app={shown} actions={actions} onClose={close} /> : null}
      {open?.kind === "restore" && shown?.restorable ? (
        <Dialog
          title={`Restore ${shown.name} ${version(shown.restorable)}?`}
          onClose={close}
          footer={
            <>
              <Button size="md" variant="ghost" onClick={close}>Cancel</Button>
              <Button size="md" variant="primary" autoFocus onClick={() => { void attempt(`Couldn't Restore ${shown.name}`, api.restore(shown.id)); close(); }}>Restore {version(shown.restorable)}</Button>
            </>
          }
        >
          <p>This brings back the program, not its data. If version {version(shown.installed)} upgraded your data, the older version may not open it.</p>
        </Dialog>
      ) : null}
      {open?.kind === "remove" && shown ? (
        <Dialog
          title={`Remove ${shown.name} from the Library?`}
          onClose={close}
          footer={
            <>
              <Button size="md" variant="ghost" autoFocus onClick={close}>Cancel</Button>
              <Button size="md" variant="danger" onClick={() => { void attempt("Couldn't Remove the App", api.removeApp(shown.id)); close(); }}>Remove from Library</Button>
            </>
          }
        >
          <p>The app itself stays in its folder and keeps working.{shown.restorable ? ` The backup of version ${version(shown.restorable)} is deleted.` : ""}</p>
        </Dialog>
      ) : null}
      {self.windows}
      <NotificationHistoryDrawer
        open={historyOpen}
        entries={toast.history}
        titleBarHeight={TITLE_BAR_HEIGHT}
        onClose={() => setHistoryOpen(false)}
        onSelect={(entry) => { toast.markRead(entry.id); goTo(entry.target?.id); }}
        onRemove={toast.removeHistory}
        onMarkAllRead={toast.markAllRead}
        onClearAll={toast.clearHistory}
      />
    </div>
  );
}
