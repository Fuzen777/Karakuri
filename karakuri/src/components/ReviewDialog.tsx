import { useState, type ReactNode } from "react";
import { Button } from "@fuzen/ui/react";
import { ArrowLeftRight, FileQuestion, PackageCheck, Power, Shield, ShieldCheck, Trash2, Undo2 } from "lucide-react";
import { api } from "../api";
import { count, megabytes, version } from "../format";
import type { Files, Review, TrackedApp } from "../types";
import { Notice } from "./AppParts";
import { Dialog } from "./Dialog";

function Fact({ icon, title, files, keep, children }: { icon: ReactNode; title: string; files?: Files; keep?: boolean; children: ReactNode }) {
  const [open, setOpen] = useState(false);
  return (
    <div className="fact" data-keep={keep || undefined}>
      {icon}
      <span>
        <b>{title}</b>
        <small>{children}</small>
        {files && files.count > 0 ? (
          <>
            <button type="button" className="link" aria-expanded={open} onClick={() => setOpen(!open)}>{open ? "Hide Files" : "Show Files"}</button>
            {open ? <pre>{files.first.join("\n")}{files.count > files.first.length ? `\n… and ${(files.count - files.first.length).toLocaleString("en-US")} more` : ""}</pre> : null}
          </>
        ) : null}
      </span>
    </div>
  );
}

export function ReviewDialog({ app, review, onClose }: { app: TrackedApp; review: Review; onClose: () => void }) {
  const clean = review.updateType === "clean";
  const added = review.installed.count - review.replaced;
  return (
    <Dialog
      title="Review First Update"
      subtitle={`${app.name} · ${version(app.installed)} → ${app.latest ? version(app.latest) : ""} · ${review.installer ? "Installer" : clean ? "Clean" : "Merge"}`}
      onClose={onClose}
      footer={
        <>
          <Button size="md" variant="ghost" onClick={() => { void api.cancel(app.id); onClose(); }}>Cancel Update</Button>
          <Button size="md" variant="primary" autoFocus onClick={() => { void api.confirm(app.id); onClose(); }}>Update App</Button>
        </>
      }
    >
      <div className="facts">
        {review.installer ? (
          <>
            <Fact icon={<PackageCheck size={16} />} title="Runs the App's Own Installer">{review.installer.silent ? "Without anything to click, except when Windows asks for permission." : "It opens its own window, and the update waits for you to finish it."}</Fact>
            <Fact icon={<Shield size={16} />} title="Can't Protect Anything">The installer decides what it changes. If your data is in the app's folder, back it up first.</Fact>
            <Fact icon={<Undo2 size={16} />} title="Can't Be Restored">There is no backup of version {version(app.installed)}.</Fact>
          </>
        ) : <>
        {review.protected.length > 0 ? (
          <Fact keep icon={<ShieldCheck size={16} />} title={`Keeps ${review.protected.join(", ")}`}>Protected: never changed, moved or deleted.</Fact>
        ) : (
          <Fact icon={<Shield size={16} />} title="Nothing Is Protected">No file or folder of this app is off limits.</Fact>
        )}
        <Fact icon={<ArrowLeftRight size={16} />} title={`Replaces ${count(review.replaced, "Program File")}`} files={review.installed}>
          {added > 0 ? `And adds ${count(added, "new one")}.` : "No new ones."}
        </Fact>
        {review.removed.count > 0 ? (
          <Fact icon={<Trash2 size={16} />} title={`Removes ${count(review.removed.count, "Old File")}`} files={review.removed}>
            {clean ? "Everything the new version doesn't have. It all goes in the backup." : "Part of the old version but not the new one. Kept in the backup."}
          </Fact>
        ) : null}
        {review.unknown.count > 0 ? (
          <Fact icon={<FileQuestion size={16} />} title={clean ? `Keeps ${count(review.unknown.count, "Dotfile")}` : `Leaves ${count(review.unknown.count, "Other File")} Alone`} files={review.unknown}>{clean ? "Often settings. Whether they're kept is in Settings." : "Not in the new version, and possibly yours."}</Fact>
        ) : null}
        <Fact icon={<Undo2 size={16} />} title={`Backs Up Version ${version(app.installed)}`}>{megabytes(review.backupSize)}, kept until the next update.</Fact>
        </>}
        {review.running ? <Fact icon={<Power size={16} />} title={`Closes ${app.reopen ? "and Reopens " : ""}${app.name}`}>It's asked to close, never forced.</Fact> : null}
      </div>
      {review.worthProtecting.length > 0 ? (
        <Notice
          tone="warning"
          title="Is Your Data in Here?"
          actions={review.worthProtecting.slice(0, 6).map((folder) => <Button size="sm" className="fix" key={folder} onClick={() => void api.protect(app.id, folder)}>Protect {folder}</Button>)}
        >
          {`${review.worthProtecting.join(", ")} may hold your data rather than the program's.${clean ? " A clean update moves it into the backup." : ""}`}
        </Notice>
      ) : null}
      {review.protected.length > 0 ? (
        <Notice tone="warning" title="Your Data Isn't Backed Up">
          The new version may upgrade it on first launch, and an older one may not open it afterwards. If it matters, back it up yourself first.
        </Notice>
      ) : null}
      {review.checksum ? null : <small>GitHub has no checksum for this file, so only its size was checked.</small>}
    </Dialog>
  );
}
