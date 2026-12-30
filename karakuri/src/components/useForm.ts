import { useEffect, useState } from "react";
import { api } from "../api";
import type { Candidate, Detected, Draft, Inspected, PatternMatch, TrackedApp } from "../types";

const EMPTY: Draft = { name: "", repository: "", pattern: "", avoid: [], folder: "", program: "", protected: [], updateType: null, reopen: true, preReleases: false, installed: "" };

/** Editing an app, adding one, or adding one that was `found`. */
export function useForm(app: TrackedApp | null, found?: Candidate, initialPage = "") {
  const [draft, setDraft] = useState<Draft>(app ?? (found ? { ...EMPTY, folder: found.folder } : EMPTY));
  const [page, setPage] = useState((app ?? found)?.repository ? `https://github.com/${(app ?? found)?.repository}` : initialPage);
  const [detected, setDetected] = useState<Detected | null>(null);
  const [inspected, setInspected] = useState<Inspected | null>(null);
  const [busy, setBusy] = useState<"detect" | "inspect" | "save" | null>(null);
  const [errors, setErrors] = useState<{ page?: string; folder?: string; save?: string }>({});
  const change = (part: Partial<Draft>) => {
    setErrors((before) => ({ ...before, save: undefined }));
    setDraft((before) => ({ ...before, ...part }));
  };

  async function run<T>(kind: "detect" | "inspect" | "save", place: "page" | "folder" | "save", work: () => Promise<T>): Promise<T | null> {
    setBusy(kind);
    setErrors({});
    try {
      return await work();
    } catch (error) {
      setErrors({ [place]: String(error) });
      return null;
    } finally {
      setBusy(null);
    }
  }

  // What the pattern finds, together with what it was asked for: an answer about an older pattern says nothing.
  const question = detected ? JSON.stringify([detected.repository, detected.tag, draft.pattern, draft.avoid]) : null;
  const [answer, setAnswer] = useState<{ question: string; match: PatternMatch } | null>(null);
  useEffect(() => {
    if (!question) return;
    let current = true;
    const [repository, tag, pattern, avoid] = JSON.parse(question) as [string, string, string, string[]];
    void api.tryPattern(repository, tag, pattern, avoid).then((match) => current && setAnswer({ question, match })).catch(() => {});
    return () => {
      current = false;
    };
  }, [question]);
  const match = answer && answer.question === question ? answer.match : null;
  const kind = detected ? (detected.files.find((file) => file.name === match?.picked)?.kind ?? null) : (app?.kind ?? null);

  async function detect(address = page, inTurn = (work: () => Promise<Detected>) => work()): Promise<Detected | null> {
    setPage(address);
    const found = await run("detect", "page", () => inTurn(() => api.detect(address)));
    setDetected(found);
    if (!found) return null;
    const isSame = found.repository.toLowerCase() === draft.repository.toLowerCase();
    change({
      repository: found.repository,
      name: isSame && draft.name ? draft.name : found.name,
      pattern: isSame && draft.pattern ? draft.pattern : (found.files.find((file) => file.kind)?.pattern ?? ""),
      avoid: isSame ? draft.avoid : [],
      preReleases: draft.preReleases || found.preRelease,
      installed: isSame ? draft.installed : "",
    });
    return found;
  }

  async function inspect(folder: string, page = detected, selectedProgram?: string) {
    change({ folder });
    const found = await run("inspect", "folder", () => api.inspect(folder, page?.name ?? draft.name, selectedProgram));
    setInspected(found);
    if (!found) return;
    const program = found.programs[0];
    change({ folder, program: program.path, protected: found.worthProtecting, installed: matching(page?.tags ?? [], program.version) ?? draft.installed });
  }

  return { draft, change, page, setPage, detected, setDetected, match, kind, inspected, busy, errors, detect, inspect, run };
}
export type Form = ReturnType<typeof useForm>;

const bare = (text: string) => text.toLowerCase().replace(/^[^\d]*/, "").replace(/(\.0)+$/, "");

/** The release a program's own version stands for. */
export function matching(tags: readonly string[], found: string | null): string | null {
  return found ? (tags.find((tag) => bare(tag) === bare(found)) ?? null) : null;
}

/** Only an installer can update an app in a folder Windows protects. */
export const blocksUpdates = (form: Form) => form.inspected?.writable === false && form.kind !== "installer";

/** Whether an app that's already on this PC can be added as it is. */
export const isComplete = ({ draft, match, errors, ...form }: Form) => Boolean(match?.picked) && draft.name.trim() !== "" && draft.program !== "" && draft.installed !== "" && !errors.folder && !blocksUpdates({ draft, match, errors, ...form }) && form.busy === null;
