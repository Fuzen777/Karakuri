import { useState, type ReactNode } from "react";
import { Button, Input, RadioCardGroup, SegmentedControl, Select, ToggleSwitch, WizardStepper } from "@fuzen/ui/react";
import { Plus, X } from "lucide-react";
import { api } from "../api";
import { megabytes, progress, stepText, version } from "../format";
import type { CommandSettings, Installed, Installing, Settings, Shortcuts, TrackedApp, UpdateType } from "../types";
import { Notice, ProgressBar } from "./AppParts";
import { Dialog } from "./Dialog";
import { PatternEditor } from "./PatternEditor";
import { blocksUpdates, isComplete, matching, useForm, type Form } from "./useForm";

const APP_STEP = { id: "app", label: "App", title: "Which App?" };
const ADD_STEPS = [
  APP_STEP,
  { id: "location", label: "Location", title: "Where Is It?" },
  { id: "protection", label: "Protection", title: "What Should Never Change?" },
];
const INSTALL_STEPS = [APP_STEP, { id: "location", label: "Install To", title: "Where Should It Go?" }];

const KINDS = { archive: "", program: "Single Program · ", installer: "Installer · " };

const Field = ({ label, hint, error, children }: { label: string; hint?: string; error?: string | null; children: ReactNode }) => (
  <div className="field">
    <span>{label}</span>
    {children}
    {error ? <small className="error" role="alert">{error}</small> : hint ? <small className="muted">{hint}</small> : null}
  </div>
);

const Toggle = ({ label, checked, onChange }: { label: string; checked: boolean; onChange: (next: boolean) => void }) => (
  <div className="toggle">
    <span>{label}</span>
    <ToggleSwitch checked={checked} onChange={onChange} ariaLabel={label} />
  </div>
);

export function PageField({ form, quiet, onDetect }: { form: Form; quiet?: boolean; onDetect?: () => void }) {
  return (
    <Field label="GitHub Page" error={form.errors.page} hint={form.detected ? undefined : "The app's address on GitHub. Any page of it works."}>
      <form className="inline" onSubmit={(event) => { event.preventDefault(); if (onDetect) onDetect(); else void form.detect(); }}>
        <Input autoFocus={!quiet} aria-label="GitHub Page" placeholder="https://github.com/owner/app" value={form.page} onChange={(event) => { form.setPage(event.target.value); form.setDetected(null); }} />
        <Button type="submit" size="md" variant={form.detected || quiet ? "secondary" : "primary"} loading={form.busy === "detect"} disabled={!form.page.trim()}>Detect</Button>
      </form>
    </Field>
  );
}

export function FileField({ form }: { form: Form }) {
  const { detected, draft, match } = form;
  const [editing, setEditing] = useState(false);
  const files = [...new Map((detected?.files ?? []).map((file) => [file.pattern, file])).values()];
  const own = detected && !files.some((file) => file.pattern === draft.pattern) ? [{ value: draft.pattern, label: match?.picked ?? draft.pattern, description: "Your Own Pattern" }] : [];
  const edit = async () => {
    if (editing || detected || (await form.detect())) setEditing(!editing);
  };
  return (
    <Field
      label="File to Download"
      error={detected && !editing && match && !match.picked ? "No file matches the pattern anymore. Choose another file, or edit the pattern." : null}
      hint={editing ? undefined : detected ? "Later versions use the file with the same name pattern." : "* stands for the version."}
    >
      <div className="inline">
        {detected ? (
          <Select
            ariaLabel="File to Download"
            value={draft.pattern}
            onChange={(pattern) => form.change({ pattern, avoid: [] })}
            options={[
              ...own,
              ...files.map((file) => ({
                value: file.pattern,
                label: file.name,
                description: file.kind ? `${KINDS[file.kind]}${megabytes(file.size)}` : "Not Supported Yet",
                disabled: !file.kind,
              })),
            ]}
          />
        ) : (
          <Input aria-label="File to Download" className="mono" readOnly value={draft.pattern} />
        )}
        <Button size="md" aria-expanded={editing} loading={form.busy === "detect"} onClick={() => void edit()}>{editing ? "Hide Pattern" : "Edit Pattern"}</Button>
      </div>
      {editing && detected ? <PatternEditor detected={detected} pattern={draft.pattern} avoid={draft.avoid} match={match} onChange={form.change} /> : null}
    </Field>
  );
}

export const NameField = ({ form }: { form: Form }) => (
  <Field label="Name">
    <Input aria-label="Name" value={form.draft.name} onChange={(event) => form.change({ name: event.target.value })} />
  </Field>
);

const CANT_WRITE = "Windows doesn't allow changes in this folder. Move the app somewhere else, or choose its installer as the file to download.";

function FolderFields({ form }: { form: Form }) {
  const { draft, inspected } = form;
  const browse = async () => {
    const folder = await api.chooseFolder(`Choose ${draft.name}'s Folder`, draft.folder);
    if (folder) await form.inspect(folder);
  };
  const cantWrite = blocksUpdates(form);
  return (
    <>
      <Field label="App Folder" error={form.errors.folder ?? (cantWrite ? CANT_WRITE : null)} hint={draft.folder ? undefined : "The folder that has the app's program."}>
        <div className="inline">
          <Input aria-label="App Folder" readOnly value={draft.folder} placeholder="No folder chosen" tooltip={draft.folder || undefined} />
          <Button size="md" variant={draft.folder ? "secondary" : "primary"} loading={form.busy === "inspect"} onClick={() => void browse()}>Browse…</Button>
        </div>
      </Field>
      {inspected || draft.program ? <ProgramFields form={form} /> : null}
    </>
  );
}

/** The app's program and its version. */
export function ProgramFields({ form }: { form: Form }) {
  const { draft, inspected } = form;
  const program = inspected?.programs.find((candidate) => candidate.path === draft.program);
  const tags = form.detected?.tags ?? [];
  const known = tags.includes(draft.installed) || !draft.installed ? tags : [draft.installed, ...tags];
  const isRead = matching(tags, program?.version ?? null) === draft.installed && draft.installed !== "";
  return (
    <>
      <Field label="Program" hint="Reopened after an update.">
        <Select
          ariaLabel="Program"
          value={draft.program}
          onChange={(path) => form.change({ program: path, installed: matching(tags, inspected?.programs.find((candidate) => candidate.path === path)?.version ?? null) ?? draft.installed })}
          options={(inspected?.programs ?? [{ path: draft.program, version: null }]).map(({ path, version: found }) => ({ value: path, label: path, description: found ?? undefined }))}
        />
      </Field>
      <Field label="Installed Version" hint={isRead ? "Read from the program." : "The program doesn't say, or says something else. Pick the version you have."}>
        {known.length > 0 ? (
          <Select ariaLabel="Installed Version" searchable={known.length > 8} placeholder="Choose…" value={draft.installed || null} onChange={(installed) => form.change({ installed })} options={known.map((tag) => ({ value: tag, label: version(tag) }))} />
        ) : (
          <Input aria-label="Installed Version" value={draft.installed} onChange={(event) => form.change({ installed: event.target.value })} />
        )}
      </Field>
    </>
  );
}

const InstallerNotice = () => (
  <Notice tone="warning" title="Its Installer Decides What Changes">Nothing can be protected, and there is no going back to an older version. If your data is in the app's folder, back it up yourself.</Notice>
);

function ProtectedField({ form }: { form: Form }) {
  const { draft, inspected } = form;
  const [problem, setProblem] = useState<string | null>(null);
  const add = async (choosing: Promise<string | null>) => {
    const chosen = await choosing;
    if (!chosen) return;
    const root = draft.folder.replace(/[\\/]+$/, "");
    const inside = chosen.toLowerCase().startsWith(`${root.toLowerCase()}\\`);
    const path = chosen.slice(root.length + 1).replaceAll("\\", "/");
    const isProgram = `${draft.program.toLowerCase()}/`.startsWith(`${path.toLowerCase()}/`);
    setProblem(!inside ? "Only what's inside the app's folder needs protecting." : isProgram ? `${draft.program} has to be updated, so it can't be protected.` : null);
    if (inside && !isProgram && !draft.protected.includes(path)) form.change({ protected: [...draft.protected, path] });
  };
  if (form.kind === "installer") return <InstallerNotice />;
  const forgotten = (inspected?.worthProtecting ?? []).filter((folder) => !draft.protected.includes(folder));
  return (
    <Field label="Protected Files and Folders" hint="Never changed, moved or deleted by an update." error={problem}>
      <div className="chips">
        {draft.protected.map((folder) => (
          <span className="chip" key={folder}>
            {folder}
            <button type="button" aria-label={`Stop Protecting ${folder}`} data-tooltip={`Stop Protecting ${folder}`} onClick={() => form.change({ protected: draft.protected.filter((other) => other !== folder) })}><X size={12} /></button>
          </span>
        ))}
        <Button size="sm" icon={<Plus size={14} />} onClick={() => void add(api.chooseFolder("Choose a Folder to Protect", draft.folder))}>Add Folder…</Button>
        <Button size="sm" icon={<Plus size={14} />} onClick={() => void add(api.chooseFile("Choose a File to Protect", draft.folder))}>Add File…</Button>
      </div>
      {forgotten.length > 0 ? (
        <Notice tone="warning" title="This May Be Your Data" actions={forgotten.slice(0, 4).map((folder) => <Button size="sm" className="fix" key={folder} onClick={() => form.change({ protected: [...draft.protected, folder] })}>Protect {folder}</Button>)}>
          {`${forgotten.join(", ")} probably isn't part of the program.${draft.updateType === "clean" ? " A clean update could move it into the backup." : ""}`}
        </Notice>
      ) : null}
    </Field>
  );
}

function UpdateTypeField({ form, standard }: { form: Form; standard: UpdateType }) {
  if (form.kind === "program" || form.kind === "installer") return null;
  return (
    <Field label="Update Type">
      <RadioCardGroup
        ariaLabel="Update Type"
        value={form.draft.updateType ?? "default"}
        onChange={(next: UpdateType | "default") => form.change({ updateType: next === "default" ? null : next })}
        options={[
          { value: "default", label: `Same as Settings (${standard === "merge" ? "Merge" : "Clean"})`, description: "Follows the default update type if you change it." },
          { value: "merge", label: "Merge", description: "Replaces the app's own files and leaves anything else in the folder alone." },
          { value: "clean", label: "Clean", description: "Empties the folder into the backup first, except what's protected." },
        ]}
      />
    </Field>
  );
}

const ReopenField = ({ form }: { form: Form }) => <Toggle label="Reopen After Updating If It Was Open" checked={form.draft.reopen} onChange={(reopen) => form.change({ reopen })} />;
const PreReleaseField = ({ form }: { form: Form }) => <Toggle label="Include Pre-Releases" checked={form.draft.preReleases} onChange={(preReleases) => form.change({ preReleases })} />;

/** The app's own folder inside `parent`, unless `parent` already is that. */
function folderFor(parent: string, name: string): string {
  const own = name.replace(/[<>:"/\\|?*]/g, "").replace(/^[. ]+|[. ]+$/g, "");
  const root = parent.replace(/[\\/]+$/, "");
  return root.split(/[\\/]/).pop()?.toLowerCase() === own.toLowerCase() ? root : `${root}\\${own}`;
}

interface InstallFieldsProps {
  name: string;
  folder: string;
  hasAppsFolder: boolean;
  shortcuts: Shortcuts;
  onFolder: (folder: string) => void;
  onAppsFolder: (folder: string) => void;
  onShortcuts: (shortcuts: Shortcuts) => void;
}

function InstallFields({ name, folder, hasAppsFolder, shortcuts, onFolder, onAppsFolder, onShortcuts }: InstallFieldsProps) {
  const browse = async () => {
    const chosen = await api.chooseFolder(hasAppsFolder ? `Choose Where ${name} Goes` : "Choose Your Apps Folder");
    if (chosen && hasAppsFolder) onFolder(folderFor(chosen, name));
    else if (chosen) onAppsFolder(chosen);
  };
  return (
    <>
      <Field label="Install To" hint={hasAppsFolder ? "A new or an empty folder." : "Choose the folder for your apps. Each one gets its own folder in it, and you can change it in Settings."}>
        <div className="inline">
          <Input aria-label="Install To" value={folder} placeholder="No folder chosen" onChange={(event) => onFolder(event.target.value)} />
          <Button size="md" variant={folder ? "secondary" : "primary"} onClick={() => void browse()}>Browse…</Button>
        </div>
      </Field>
      <Toggle label="Start Menu Shortcut" checked={shortcuts.startMenu} onChange={(startMenu) => onShortcuts({ ...shortcuts, startMenu })} />
      <Toggle label="Desktop Shortcut" checked={shortcuts.desktop} onChange={(desktop) => onShortcuts({ ...shortcuts, desktop })} />
    </>
  );
}

function InstallProgress({ name, installing }: { name: string; installing: Installing | null }) {
  const [picked, setPicked] = useState<string | null>(null);
  if (installing && installing.programs.length > 0) {
    const program = picked ?? installing.programs[0].path;
    return (
      <Field label="Which One Opens the App?" hint="The download has several programs.">
        <div className="inline">
          <Select ariaLabel="Program" value={program} onChange={setPicked} options={installing.programs.map(({ path, version: found }) => ({ value: path, label: path, description: found ?? undefined }))} />
          <Button size="md" variant="primary" onClick={() => void api.pickProgram(program)}>Continue</Button>
        </div>
      </Field>
    );
  }
  const status = installing ? { ...installing, restoring: false } : null;
  return (
    <div className="working">
      <ProgressBar value={status ? progress(status) : null} label={`Installing ${name}`} />
      <small>{status ? stepText(name, status, true) : "Starting"}</small>
    </div>
  );
}

interface AddDialogProps {
  repository?: string;
  onAdded: () => void;
  settings: Settings;
  installing: Installing | null;
  onSettings: (part: Partial<Settings>) => void;
  onOpen: (id: string) => void;
  onClose: () => void;
}

export function AddDialog({ repository, onAdded, settings, installing, onSettings, onOpen, onClose }: AddDialogProps) {
  const form = useForm(null, undefined, repository ? `https://github.com/${repository}` : "");
  const [step, setStep] = useState(0);
  const [installs, setInstalls] = useState(false);
  const [place, setPlace] = useState<string | null>(null);
  const [shortcuts, setShortcuts] = useState(settings.shortcuts);
  const [installed, setInstalled] = useState<Installed | null>(null);
  const { draft } = form;
  const standard = settings.defaultUpdateType;
  const target = place ?? (settings.appsFolder ? folderFor(settings.appsFolder, draft.name) : "");
  const install = async () => {
    const done = await form.run("save", "save", () => api.installApp({ ...draft, folder: target, program: "", protected: [], installed: "" }, shortcuts));
    if (done) setInstalled(done);
  };

  if (installed) {
    return (
      <Dialog
        title={`${draft.name} Is Installed`}
        onClose={onClose}
        footer={
          <>
            <Button size="md" variant="ghost" onClick={onAdded}>Done</Button>
            <Button size="md" variant="primary" autoFocus onClick={() => { onOpen(installed.id); onAdded(); }}>Open App</Button>
          </>
        }
      >
        <p>It's in {target}, and its updates show up in your library.</p>
        {installed.missedShortcuts ? <Notice tone="warning" title="Couldn't Make Every Shortcut">You can make one from the app's menu, with Show in Folder.</Notice> : null}
      </Dialog>
    );
  }
  if (installs && form.busy === "save") {
    return (
      <Dialog
        title={`Installing ${draft.name}`}
        // Escape is too easy to press by accident here.
        onClose={() => {}}
        footer={<Button size="md" variant="ghost" disabled={installing?.step === "replacing"} onClick={() => void api.cancelInstall()}>Cancel</Button>}
      >
        <InstallProgress name={draft.name} installing={installing} />
      </Dialog>
    );
  }
  const steps = installs ? INSTALL_STEPS : ADD_STEPS;
  const ready = [Boolean(form.match?.picked) && draft.name.trim() !== "", installs ? target.trim() !== "" && form.kind !== "installer" : isComplete(form), true][step] && form.busy === null;
  const next = async () => {
    if (step === 1 && installs) return install();
    if (step < 2) return setStep(step + 1);
    const id = await form.run("save", "save", () => api.addApp(draft));
    if (id) onAdded();
  };
  return (
    <Dialog
      title={steps[step]!.title}
      onClose={onClose}
      footer={
        <>
          <span className="spacer" />
          <Button size="md" variant="ghost" onClick={() => (step === 0 ? onClose() : setStep(step - 1))}>{step === 0 ? "Cancel" : "Back"}</Button>
          <Button size="md" variant={ready ? "primary" : "secondary"} disabled={!ready} loading={form.busy === "save"} onClick={() => void next()}>{step === 2 ? "Add App" : step === 1 && installs ? "Install App" : "Next"}</Button>
        </>
      }
    >
      <WizardStepper steps={steps} activeIndex={step} pace="repeat">
        <div className="form">
          {step === 0 ? <><PageField form={form} />{form.detected ? <><NameField form={form} /><FileField form={form} /></> : null}</> : null}
          {step === 1 ? (
            <>
              <SegmentedControl ariaLabel="Is It Installed?" value={installs ? "install" : "have"} onChange={(next) => { setInstalls(next === "install"); form.change({}); }} options={[{ value: "have", label: "Already Installed" }, { value: "install", label: "Install It for Me" }]} />
              {installs && form.kind === "installer" ? (
                <Notice tone="warning" title="This One Installs Itself">Run its installer first, then come back and choose Already Installed. Updates can be done from here.</Notice>
              ) : installs ? (
                <InstallFields name={draft.name} folder={target} hasAppsFolder={settings.appsFolder !== null} shortcuts={shortcuts} onFolder={setPlace} onAppsFolder={(appsFolder) => { setPlace(null); onSettings({ appsFolder }); }} onShortcuts={setShortcuts} />
              ) : <><FolderFields form={form} /><ReopenField form={form} /></>}
            </>
          ) : null}
          {step === 2 ? <><ProtectedField form={form} /><UpdateTypeField form={form} standard={standard} /></> : null}
          {form.errors.save ? <Notice tone="error" title={installs ? "Couldn't Install the App" : "Couldn't Add the App"}>{form.errors.save}</Notice> : null}
        </div>
      </WizardStepper>
    </Dialog>
  );
}

const DEFAULT_COMMAND: CommandSettings = { executable: "", arguments: [], directory: null, timeoutSeconds: 60 };

function CommandFields({ command, folder, needsApproval, onChange }: {
  command: CommandSettings;
  folder: string;
  needsApproval: boolean;
  onChange: (command: CommandSettings) => void;
}) {
  const change = (part: Partial<CommandSettings>) => onChange({ ...command, ...part });
  const choose = async () => {
    const executable = await api.chooseProgram(command.executable || undefined, "Choose the Post-Update Program");
    if (executable) change({ executable });
  };
  const workingFolder = async () => {
    const directory = await api.chooseFolder("Choose the Working Folder", command.directory ?? folder);
    if (directory) change({ directory });
  };
  return (
    <>
      {needsApproval ? <Notice tone="warning" title="Approval Needed on This PC">Save Changes to review the command. It cannot run here until you approve it.</Notice> : null}
      <Field label="Post-Update Program" hint="Runs after archive and single program updates, before reopening. A failed command leaves the updated app closed.">
        <div className="inline">
          <Input aria-label="Post-Update Program" readOnly value={command.executable} tooltip={command.executable || undefined} placeholder="Choose an .exe file" />
          <Button size="md" onClick={() => void choose()}>Choose EXE…</Button>
        </div>
      </Field>
      <Field label="Arguments" hint="One argument per field. Paths with spaces need no quotes. Use full paths for scripts outside the app folder.">
        {command.arguments.map((value, index) => (
          <div className="inline" key={index}>
            <Input aria-label={`Argument ${index + 1}`} value={value} onChange={(event) => change({ arguments: command.arguments.map((item, position) => position === index ? event.target.value : item) })} />
            <Button size="sm" className="square" variant="ghost" aria-label={`Remove Argument ${index + 1}`} icon={<X size={14} />} onClick={() => change({ arguments: command.arguments.filter((_, position) => position !== index) })} />
          </div>
        ))}
        <div><Button size="sm" icon={<Plus size={14} />} onClick={() => change({ arguments: [...command.arguments, ""] })}>Add Argument</Button></div>
      </Field>
      <Field label="Working Folder">
        <div className="inline">
          <Input aria-label="Working Folder" readOnly value={command.directory ?? ""} placeholder="App folder" tooltip={command.directory ?? folder} />
          {command.directory ? <Button size="sm" variant="ghost" onClick={() => change({ directory: null })}>Use App Folder</Button> : null}
          <Button size="md" onClick={() => void workingFolder()}>Choose…</Button>
        </div>
      </Field>
      <Field label="Timeout in Seconds" hint="1 to 300 seconds. Only the command and its child processes are stopped on timeout.">
        <Input aria-label="Timeout in Seconds" type="number" min={1} max={300} value={command.timeoutSeconds || ""} onChange={(event) => change({ timeoutSeconds: Number(event.target.value) })} />
      </Field>
      <Notice tone="warning" title="Only Run Commands You Trust">Commands run with your Windows permissions and can change protected files and other apps. Arguments are saved in the library. Command output stays in update history.</Notice>
    </>
  );
}

export function EditDialog({ app, standard, onClose }: { app: TrackedApp; standard: UpdateType; onClose: () => void }) {
  const form = useForm(app);
  const [enabled, setEnabled] = useState(Boolean(app.postUpdate));
  const [command, setCommand] = useState(app.postUpdate ?? DEFAULT_COMMAND);
  const invalidCommand = enabled && (!command.executable || !Number.isInteger(command.timeoutSeconds) || command.timeoutSeconds < 1 || command.timeoutSeconds > 300);
  const { draft } = form;
  const pageChanged = form.page !== `https://github.com/${draft.repository}` && !form.detected;
  const patternChanged = draft.pattern !== app.pattern || draft.avoid.join() !== app.avoid.join();
  const save = async () => {
    const saved = await form.run("save", "save", async () => {
      await api.editApp(app.id, draft, enabled ? command : null);
      return true;
    });
    if (saved) onClose();
  };
  return (
    <Dialog
      title={`Edit ${app.name}`}
      onClose={onClose}
      footer={
        <>
          <Button size="md" variant="ghost" onClick={onClose}>Cancel</Button>
          <Button size="md" variant="primary" loading={form.busy === "save"} disabled={invalidCommand || form.busy !== null || pageChanged || !draft.name.trim() || !draft.pattern || (patternChanged && !form.match?.picked) || !draft.installed || Boolean(form.errors.folder) || blocksUpdates(form)} onClick={() => void save()}>Save Changes</Button>
        </>
      }
    >
      <div className="form">
        <NameField form={form} />
        <PageField form={form} />
        <FileField form={form} />
        <FolderFields form={form} />
        <ProtectedField form={form} />
        <UpdateTypeField form={form} standard={standard} />
        <ReopenField form={form} />
        <PreReleaseField form={form} />
        <Toggle label="Run a Post-Update Command" checked={enabled} onChange={setEnabled} />
        {enabled ? <CommandFields command={command} folder={draft.folder} needsApproval={Boolean(app.postUpdate && !app.commandApproved)} onChange={setCommand} /> : null}
        {form.errors.save ? <Notice tone="error" title="Couldn't Save">{form.errors.save}</Notice> : null}
      </div>
    </Dialog>
  );
}
