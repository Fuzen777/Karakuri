import type { ReactNode } from "react";
import { Button, RadioCardGroup, SegmentedControl, Select, ToggleSwitch } from "@fuzen/ui/react";
import { BACKDROP_PER_THEME_NOTE, BackdropPicker, type BackdropChoice } from "@fuzen/ui/tauri/react";
import { api } from "../api";
import type { AppInfo, Settings, UpdateType } from "../types";

const Row = ({ label, hint, children }: { label: string; hint?: string; children: ReactNode }) => (
  <div className="setting">
    <span><b>{label}</b>{hint ? <small>{hint}</small> : null}</span>
    {children}
  </div>
);

const Group = ({ title, children }: { title: string; children: ReactNode }) => (
  <section className="group">
    <h2>{title}</h2>
    <div className="group-card">{children}</div>
  </section>
);

const CHECKS = [
  { value: "1", label: "Every Hour" },
  { value: "6", label: "Every 6 Hours" },
  { value: "12", label: "Twice a Day" },
  { value: "24", label: "Every Day" },
  { value: "168", label: "Every Week" },
  { value: "0", label: "Only When I Ask" },
];

interface SettingsViewProps {
  settings: Settings;
  /** What the current theme shows behind the window. */
  transparency: BackdropChoice;
  info: AppInfo | null;
  about: ReactNode;
  onChange: (part: Partial<Settings>) => void;
  onTransparency: (next: BackdropChoice) => void;
}

export function SettingsView({ settings, transparency, info, about, onChange, onTransparency }: SettingsViewProps) {
  const toggle = (key: "watchClipboard" | "keepDotfiles" | "notify" | "keepInTray" | "startWithWindows", label: string) => (
    <ToggleSwitch checked={settings[key]} onChange={(next) => onChange({ [key]: next })} ariaLabel={label} />
  );
  const chooseAppsFolder = async () => {
    const appsFolder = await api.chooseFolder("Choose Your Apps Folder", settings.appsFolder ?? undefined);
    if (appsFolder) onChange({ appsFolder });
  };
  return (
    <div className="settings">
      <Group title="Updates">
        <Row label="Check for Updates">
          <Select ariaLabel="Check for Updates" className="narrow" value={String(settings.checkHours)} onChange={(hours) => onChange({ checkHours: Number(hours) })} options={CHECKS} />
        </Row>
        <div className="setting" data-stacked>
          <span><b>Default Update Type</b><small>Used by every app that doesn't have its own.</small></span>
          <RadioCardGroup
            ariaLabel="Default Update Type"
            value={settings.defaultUpdateType}
            onChange={(defaultUpdateType: UpdateType) => onChange({ defaultUpdateType })}
            options={[
              { value: "merge", label: "Merge", description: "Replaces an app's own files and leaves anything else in its folder alone." },
              { value: "clean", label: "Clean", description: "Empties the folder into the backup first, except what's protected." },
            ]}
          />
        </div>
        <Row label="Keep Dotfiles in Clean Updates" hint="Files and folders starting with a dot, at the top of an app's folder, are often your settings.">{toggle("keepDotfiles", "Keep Dotfiles in Clean Updates")}</Row>
      </Group>
      <Group title="New Apps">
        <Row label="Suggest Apps From the Clipboard" hint="While Karakuri runs, save repository names from newly copied GitHub links in Pending. GitHub is contacted only during setup. Turning this off keeps existing suggestions.">{toggle("watchClipboard", "Suggest Apps From the Clipboard")}</Row>
        <Row label="Apps Folder" hint={settings.appsFolder ?? "Each app you install gets its own folder in it."}>
          <Button size="md" onClick={() => void chooseAppsFolder()}>{settings.appsFolder ? "Change…" : "Choose…"}</Button>
        </Row>
        <Row label="Start Menu Shortcut"><ToggleSwitch checked={settings.shortcuts.startMenu} onChange={(startMenu) => onChange({ shortcuts: { ...settings.shortcuts, startMenu } })} ariaLabel="Start Menu Shortcut" /></Row>
        <Row label="Desktop Shortcut"><ToggleSwitch checked={settings.shortcuts.desktop} onChange={(desktop) => onChange({ shortcuts: { ...settings.shortcuts, desktop } })} ariaLabel="Desktop Shortcut" /></Row>
      </Group>
      <Group title="Background">
        <Row label="Keep Running in the Tray" hint="Closing the window doesn't stop the checks.">{toggle("keepInTray", "Keep Running in the Tray")}</Row>
        {info?.isDev ? null : <Row label="Start with Windows" hint="Starts in the tray, without opening the window.">{toggle("startWithWindows", "Start with Windows")}</Row>}
        <Row label="Desktop Notifications" hint="For new versions and finished updates while you're elsewhere.">{toggle("notify", "Desktop Notifications")}</Row>
      </Group>
      <Group title="Appearance">
        <Row label="Theme">
          <SegmentedControl ariaLabel="Theme" value={settings.theme} onChange={(theme) => onChange({ theme })} options={[{ value: "auto", label: "Auto" }, { value: "light", label: "Light" }, { value: "dark", label: "Dark" }]} />
        </Row>
        <Row label="Window Transparency" hint={BACKDROP_PER_THEME_NOTE}>
          <BackdropPicker {...transparency} onChange={onTransparency} />
        </Row>
      </Group>
      <section className="group">
        <h2>About</h2>
        {about}
        {info?.dataFolder ? <p className="data-folder">Your library is in {info.dataFolder}</p> : null}
      </section>
    </div>
  );
}
