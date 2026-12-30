import { useCallback, useEffect, useRef, useState } from "react";
import { Button, Input } from "@fuzen/ui/react";
import { ChevronDown, FileSearch, FolderSearch, Search } from "lucide-react";
import { api } from "../api";
import { count, version } from "../format";
import type { Candidate, Draft, SearchResult } from "../types";
import { Notice, ProgressBar } from "./AppParts";
import { FileField, NameField, PageField, ProgramFields } from "./AppForm";
import { Dialog } from "./Dialog";
import { isComplete, useForm } from "./useForm";

/** Asks GitHub about one app at a time, and stops once it refuses or the dialog is closed. */
class Line {
  private last: Promise<unknown> = Promise.resolve();
  private refusal: unknown = null;
  private isOpen = true;

  add<T>(work: () => Promise<T>): Promise<T> {
    const turn = this.last.then(async () => {
      if (!this.isOpen) throw "Closed";
      if (this.refusal) throw this.refusal;
      try {
        return await work();
      } catch (error) {
        if (String(error).includes("hourly limit")) this.refusal = error;
        throw error;
      }
    });
    this.last = turn.catch(() => {});
    return turn;
  }

  close() {
    this.isOpen = false;
  }

  /** The limit may be over: the next one asks again. */
  retry() {
    this.refusal = null;
  }
}

interface RowState {
  draft: Draft;
  isReady: boolean;
}

interface RowProps {
  found: Candidate;
  line: Line;
  chosen: boolean;
  setChosen: (chosen: boolean) => void;
  problem: string | undefined;
  disabled: boolean;
  onState: (folder: string, state: RowState) => void;
}

function Row({ found, line, chosen, setChosen, problem, disabled, onState }: RowProps) {
  const form = useForm(null, found);
  const { draft, detected } = form;
  const [isOpen, setOpen] = useState(false);
  const [results, setResults] = useState<SearchResult[] | null>(null);
  const [searching, setSearching] = useState(false);
  const [searchProblem, setSearchProblem] = useState<string | null>(null);
  const started = useRef(false);

  const lookUp = async (page?: string) => {
    const answer = await form.detect(page, (work) => line.add(work));
    if (answer) await form.inspect(found.folder, answer, found.selectedProgram);
    return answer !== null;
  };
  const start = useRef(lookUp);
  useEffect(() => {
    if (started.current || !found.isSure) return;
    started.current = true;
    void start.current();
  }, [found.isSure]);

  const isReady = isComplete(form);
  useEffect(() => onState(found.folder, { draft, isReady }), [onState, found.folder, draft, isReady]);

  const toggle = async (next: boolean) => {
    setChosen(next);
    if (!next || isReady) return;
    line.retry();
    if (!detected && form.page.trim()) await lookUp();
    setOpen(true);
  };
  const search = async () => {
    setOpen(true);
    setSearching(true);
    setSearchProblem(null);
    try {
      setResults(await api.search(found.name));
    } catch (error) {
      setSearchProblem(String(error));
    } finally {
      setSearching(false);
    }
  };
  const pick = async (repository: string) => {
    line.retry();
    setResults(null);
    if (await lookUp(`https://github.com/${repository}`)) setChosen(true);
  };

  const missing = !detected ? null : !form.match ? null : !form.match.picked ? "Choose the file" : !draft.program ? "Choose the program" : !draft.installed ? "Choose the installed version" : null;
  const about = form.busy ? "Looking it up on GitHub" : (form.errors.page ?? form.errors.folder ?? (isReady ? `${draft.repository} · ${version(draft.installed)}` : (missing ?? (found.repository ? `${found.repository} · Not sure` : "No GitHub page found"))));
  const needsSearch = !detected && !form.page.trim();
  return (
    <div className="row found">
      <div className="found-main">
        <input type="checkbox" aria-label={draft.name || found.name} checked={chosen && isReady} disabled={disabled || form.busy !== null || (needsSearch && !isReady)} onChange={(event) => void toggle(event.target.checked)} />
        <span className="name">
          <b data-tooltip={found.folder}>{draft.name || found.name}</b>
          <small data-problem={Boolean(form.errors.page ?? form.errors.folder) || undefined}>{about}</small>
        </span>
        {needsSearch ? <Button size="sm" variant="ghost" icon={<Search size={14} />} loading={searching} disabled={disabled} onClick={() => void search()}>Search GitHub</Button> : null}
        <Button size="sm" variant="ghost" className="square fold" icon={<ChevronDown size={14} />} aria-expanded={isOpen} tooltip={isOpen ? "Hide Details" : "Show Details"} aria-label={`${isOpen ? "Hide" : "Show"} Details of ${draft.name || found.name}`} disabled={disabled} onClick={() => setOpen(!isOpen)} />
      </div>
      {problem ? <small className="error found-problem" role="alert">{problem}</small> : null}
      {isOpen ? (
        <div className="form found-details">
          <small className="found-folder">{found.folder}</small>
          {searchProblem ? <Notice tone="error" title="Couldn't Search GitHub">{searchProblem}</Notice> : null}
          {results?.length === 0 ? <small className="muted">GitHub has nothing with this name. If you know the page, paste it here.</small> : null}
          {results && results.length > 0 ? (
            <div className="search-results">
              {results.map((result) => (
                <button type="button" key={result.repository} onClick={() => void pick(result.repository)}>
                  <b>{result.repository}</b>
                  <small>{`${result.stars.toLocaleString()} stars${result.about ? ` · ${result.about}` : ""}`}</small>
                </button>
              ))}
            </div>
          ) : null}
          <PageField form={form} quiet onDetect={() => void lookUp()} />
          {detected ? <><NameField form={form} /><FileField form={form} /><ProgramFields form={form} /></> : null}
        </div>
      ) : null}
    </div>
  );
}

/** Lists the apps in a folder with what was found about each, for the user to tick. */
export function FindDialog({ start, onAdded, onClose }: { start: string | null; onAdded: (names: string[]) => void; onClose: () => void }) {
  const [folder, setFolder] = useState(start);
  const [program, setProgram] = useState<string | null>(null);
  const [found, setFound] = useState<Candidate[] | null>(null);
  const [problem, setProblem] = useState<string | null>(null);
  const [looking, setLooking] = useState(false);
  const [choices, setChoices] = useState<Record<string, boolean>>({});
  const [states, setStates] = useState<Record<string, RowState>>({});
  const [problems, setProblems] = useState<Record<string, string>>({});
  const [adding, setAdding] = useState(false);
  const [line, setLine] = useState(() => new Line());
  const onState = useCallback((key: string, state: RowState) => setStates((before) => ({ ...before, [key]: state })), []);

  const close = () => {
    line.close();
    onClose();
  };
  const browse = async (single: boolean) => {
    const chosen = single
      ? await api.chooseProgram(folder ?? undefined)
      : await api.chooseFolder("Choose the Folder with Your Apps", folder ?? undefined);
    if (!chosen) return;
    line.close();
    setLine(new Line());
    setProgram(single ? chosen : null);
    if (!single) setFolder(chosen);
    setFound(null);
    setChoices({});
    setStates({});
    setProblems({});
    setProblem(null);
    setLooking(true);
    try {
      if (single) {
        const app = await api.findProgram(chosen);
        setFolder(app.folder);
        setFound([app]);
      } else {
        setFound(await api.findApps(chosen));
      }
    } catch (error) {
      setProblem(String(error));
    } finally {
      setLooking(false);
    }
  };

  const chosen = (app: Candidate) => choices[app.folder] ?? app.isSure;
  const ready = (found ?? []).filter((app) => states[app.folder]?.isReady);
  const ticked = ready.filter(chosen);
  const toggleReady = () => {
    const select = ticked.length === 0;
    setChoices((before) => {
      const next = { ...before };
      for (const app of ready) next[app.folder] = select;
      return next;
    });
  };
  const add = async () => {
    setAdding(true);
    setProblems({});
    const added: string[] = [];
    const failed: Record<string, string> = {};
    for (const app of ticked) {
      const { draft } = states[app.folder];
      try {
        await api.addApp(draft);
        added.push(app.folder);
      } catch (error) {
        failed[app.folder] = String(error);
      }
    }
    setAdding(false);
    if (added.length > 0) onAdded(added.map((key) => states[key].draft.name));
    if (Object.keys(failed).length === 0) return close();
    setProblems(failed);
    setFound((before) => before?.filter((app) => !added.includes(app.folder)) ?? null);
  };

  return (
    <Dialog
      wide
      title="Find Apps in a Folder"
      onClose={close}
      footer={
        <>
          {found && found.length > 0 ? <small aria-live="polite">{ticked.length} of {found.length} ticked</small> : null}
          {found && found.length > 0 ? (
            <Button size="sm" variant="ghost" disabled={adding || ready.length === 0} onClick={toggleReady}>{ticked.length ? "Select None" : "Select All"}</Button>
          ) : null}
          <span className="spacer" />
          <Button size="md" variant="ghost" onClick={close}>Cancel</Button>
          <Button size="md" variant={ticked.length > 0 ? "primary" : "secondary"} disabled={ticked.length === 0} loading={adding} onClick={() => void add()}>{ticked.length > 0 ? `Add ${count(ticked.length, "App")}` : "Add Apps"}</Button>
        </>
      }
    >
      <div className="inline">
        <Input aria-label={program ? "Program" : "Folder"} readOnly value={program ?? folder ?? ""} placeholder="No folder chosen" tooltip={program || folder || undefined} />
        <Button size="md" autoFocus variant={found || looking ? "secondary" : "primary"} icon={<FolderSearch size={15} />} disabled={looking || adding} onClick={() => void browse(false)}>Choose Folder…</Button>
        <Button size="md" variant="secondary" icon={<FileSearch size={15} />} disabled={looking || adding} onClick={() => void browse(true)}>Choose EXE…</Button>
      </div>
      {!found && !looking && !problem ? <p className="found-hint">Choose the folder that holds your apps, each in a folder of its own, or choose one app’s .exe file. Nothing is added until you say so.</p> : null}
      {looking ? <div className="working"><ProgressBar value={null} label="Looking Through the Folder" /><small>{program ? "Looking at the program" : "Looking through the folder"}</small></div> : null}
      {problem ? <Notice tone="error" title={program ? "Couldn't Read This Program" : "Couldn't Look in This Folder"}>{problem}</Notice> : null}
      {found?.length === 0 ? <Notice tone="neutral" title="No New Apps Here">Choose the folder above your apps' own folders. Apps already in a library aren't listed.</Notice> : null}
      {found && found.length > 0 ? <div className="rows found-list">{found.map((app) => <Row key={app.folder} found={app} line={line} chosen={chosen(app)} setChosen={(value) => setChoices((before) => ({ ...before, [app.folder]: value }))} problem={problems[app.folder]} disabled={adding} onState={onState} />)}</div> : null}
    </Dialog>
  );
}
