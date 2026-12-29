import { useEffect, useId, useState } from "react";
import { Button } from "@fuzen/ui/react";
import { ImagePlus } from "lucide-react";
import { api } from "../api";
import type { IconChoice, Icons, TrackedApp } from "../types";
import { LetterMark } from "./AppParts";
import { Dialog } from "./Dialog";

type Kind = IconChoice["kind"];

const CHOICES: readonly { kind: Kind; label: string; about: string; missing?: string }[] = [
  { kind: "automatic", label: "Automatic", about: "The program's icon, or the folder's when the program only has a default one." },
  { kind: "folder", label: "Folder's Icon", about: "The one Windows shows for the app's folder.", missing: "This folder has no icon of its own." },
  { kind: "program", label: "Program's Icon", about: "The one inside the program.", missing: "This program has no icon." },
  { kind: "picture", label: "Your Picture", about: "An .ico or .png file. Karakuri keeps its own copy." },
];

/** A choice shows in the library at once, and never changes the app's own files. */
export function IconDialog({ app, onClose }: { app: TrackedApp; onClose: () => void }) {
  const name = useId();
  const [icons, setIcons] = useState<Icons | null>(null);
  const [problem, setProblem] = useState<string | null>(null);
  const chosen = JSON.stringify(app.icon);
  useEffect(() => {
    let current = true;
    void api.icons(app.id).then((found) => current && setIcons(found)).catch((error) => current && setProblem(String(error)));
    return () => {
      current = false;
    };
  }, [app.id, chosen]);

  const attempt = async (work: () => Promise<unknown>) => {
    setProblem(null);
    try {
      await work();
    } catch (error) {
      setProblem(String(error));
    }
  };
  const findPicture = () => attempt(async () => {
    const path = await api.findPicture();
    if (path) await api.choosePicture(app.id, path);
  });
  const choose = (kind: Kind) => (kind === "picture" ? findPicture() : attempt(() => api.chooseIcon(app.id, { kind })));

  if (!icons && !problem) return null;
  return (
    <Dialog title="Change Icon" subtitle={app.name} onClose={onClose} footer={<Button size="md" variant="primary" autoFocus onClick={onClose}>Done</Button>}>
      <div className="icon-choices" role="radiogroup" aria-label="Icon">
        {CHOICES.map(({ kind, label, about, missing }) => {
          const isMissing = missing !== undefined && !icons?.[kind];
          return (
            <label key={kind} className="icon-choice" data-disabled={isMissing || undefined}>
              <input type="radio" name={name} checked={app.icon.kind === kind} disabled={isMissing} onChange={() => void choose(kind)} />
              {icons?.[kind] ? <img className="mark" src={icons[kind]} alt="" draggable={false} /> : kind === "automatic" ? <LetterMark name={app.name} /> : <span className="mark" data-none><ImagePlus size={16} aria-hidden="true" /></span>}
              <span><b>{label}</b><small>{isMissing ? missing : about}</small></span>
            </label>
          );
        })}
      </div>
      {app.icon.kind === "picture" ? <div><Button size="sm" onClick={() => void findPicture()}>Choose Another Picture…</Button></div> : null}
      {problem ? <small className="error" role="alert">{problem}</small> : null}
    </Dialog>
  );
}
