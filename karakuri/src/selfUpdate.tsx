import { useMemo, useState } from "react";
import { compareVersions, parseChangelog, parseOfferReleases, releasesBetween, toUpdateOfferState } from "@fuzen/ui/core";
import { TitleBarUpdateButton, useToast, WhatsNewAboutCard, WhatsNewModal } from "@fuzen/ui/react";
import { useFuzenUpdater } from "@fuzen/ui/tauri/react";
import { api } from "./api";
import type { AppInfo, Settings, Snapshot } from "./types";

/** What a notification about Karakuri itself leads to, where others carry an app's id. */
export const SELF = "karakuri";
const PAGE = "https://github.com/Fuzen777/Karakuri";

// Missing until the first release.
const changelog = Object.values(import.meta.glob<string>("../../CHANGELOG.md", { query: "?raw", import: "default", eager: true }))[0] ?? "";

/** The app whose files are being changed, which Karakuri waits for before it restarts. */
function beingChanged({ apps, installing }: Snapshot): string | undefined {
  if (installing?.step === "replacing") return installing.name;
  return apps.find(({ status }) => status.kind === "working" && (status.step === "replacing" || status.step === "postUpdate" || status.step === "installing"))?.name;
}

/** Karakuri's own updates and What's New: the button in the title bar, the card in Settings, and their windows. */
export function useSelfUpdate(info: AppInfo | null, library: Snapshot | null, save: (part: Partial<Settings>) => Promise<void>) {
  const { show } = useToast();
  const settings = library?.settings;
  const [asked, setAsked] = useState<"post-update" | "history" | null>(null);
  const [offering, setOffering] = useState(false);
  /** What's New opens by itself once at most. */
  const [settled, setSettled] = useState(false);

  const releases = useMemo(() => parseChangelog(api.pretend?.changelog ?? changelog), []);
  const current = info?.version ?? "";
  const seen = settings?.seenVersion ?? null;
  const isNewer = Boolean(current && seen && compareVersions(current, seen) > 0);
  const unseen = isNewer ? releasesBetween(releases, seen!, current) : [];
  const opensByItself = Boolean(settings?.showWhatsNew) && unseen.length > 0 && !settled;
  const shown = asked ?? (opensByItself ? "post-update" : null);

  const openNews = () => setAsked(unseen.length > 0 ? "post-update" : "history");
  const updater = useFuzenUpdater({
    onPersistMode: (selfUpdate) => save({ selfUpdate }),
    onReadyToast: (toast) => show({ ...toast, action: { label: "Restart Now", onClick: () => restart() } }),
    onResultToast: (toast, result) => {
      // What's New says it already.
      if (result.outcome !== "updated" || !opensByItself) show(toast);
    },
    onOpenWhatsNew: openNews,
  });
  const snapshot = api.pretend ? api.pretend.updater : updater.snapshot;
  const offer = snapshot ? toUpdateOfferState(snapshot) : null;

  const restart = () => {
    if (library?.installing) {
      show({ tone: "info", title: `${library.installing.name} Is Being Installed`, message: "Finish or cancel it first, then restart Karakuri." });
      return;
    }
    const name = library ? beingChanged(library) : undefined;
    if (name) show({ tone: "info", title: "Karakuri Restarts in a Moment", message: `${name} is being updated. Karakuri restarts once that's done.` });
    // The card and a notification say what went wrong.
    updater.apply().catch(() => {});
  };
  const download = () => void updater.download().catch(() => {});
  const check = () => void updater.checkNow().catch(() => {});

  if (!info || !settings) return { button: null, card: null, windows: null, isOpen: false };

  const name = info.isDev ? "Karakuri Dev" : "Karakuri";
  const icon = <img src={info.isDev ? "/icon-dev.svg" : "/favicon.svg"} alt="" width={40} height={40} draggable={false} />;
  const openLink = (url: string) => void api.openLink(url).catch(() => {});
  const markSeen = () => {
    setSettled(true);
    if (isNewer) void save({ seenVersion: current });
  };

  const button = info.updatesItself ? (
    <TitleBarUpdateButton
      snapshot={snapshot}
      onClick={() => {
        if (snapshot?.phase === "ready") restart();
        else setOffering(true);
      }}
    />
  ) : null;

  const card = (
    <WhatsNewAboutCard
      appName={name}
      appIcon={icon}
      version={current}
      hasUnseen={unseen.length > 0}
      autoOpen={settings.showWhatsNew}
      onOpenWhatsNew={openNews}
      onToggleAutoOpen={(showWhatsNew) => {
        setSettled(true);
        void save({ showWhatsNew });
      }}
      updater={
        info.updatesItself && snapshot
          ? {
              snapshot,
              idleActivityDetail: "no app being updated",
              onCheckNow: check,
              onViewUpdate: () => setOffering(true),
              onDownloadAndInstall: download,
              onCancelDownload: () => void updater.cancel(),
              onRestartToUpdate: restart,
              onRetry: download,
              onOpenReleasePage: () => openLink(`${PAGE}/releases`),
              onSwitchToPortable: () => updater.switchToPortable().catch(() => {}),
              onRepairInstallation: () => updater.repairInstallation().catch(() => {}),
              onChangeMode: (mode) => void updater.setMode(mode).catch(() => {}),
            }
          : undefined
      }
    />
  );

  const windows = (
    <>
      {offering && snapshot && offer ? (
        <WhatsNewModal
          open
          mode="offer"
          appName={name}
          appIcon={icon}
          repoUrl={PAGE}
          currentVersion={current}
          releases={parseOfferReleases(snapshot)}
          offer={offer}
          manageTooltips={false}
          onClose={() => setOffering(false)}
          onOpenExternal={openLink}
          onInstallUpdate={() => (snapshot.phase === "ready" ? restart() : download())}
          onCancelDownload={() => void updater.cancel()}
          onRetryUpdate={download}
        />
      ) : null}
      {shown ? (
        <WhatsNewModal
          open
          mode={shown}
          appName={name}
          appIcon={icon}
          repoUrl={PAGE}
          currentVersion={current}
          previousVersion={shown === "post-update" ? seen : null}
          releases={shown === "post-update" ? unseen : releases}
          manageTooltips={false}
          onClose={() => {
            markSeen();
            setAsked(null);
          }}
          onOpenHistory={
            shown === "post-update"
              ? () => {
                  markSeen();
                  setAsked("history");
                }
              : undefined
          }
          onOpenExternal={openLink}
        />
      ) : null}
    </>
  );
  return { button, card, windows, isOpen: offering || shown !== null };
}
