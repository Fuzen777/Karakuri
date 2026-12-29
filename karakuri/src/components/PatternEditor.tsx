import { useState } from "react";
import { Input, ToggleSwitch } from "@fuzen/ui/react";
import { Check } from "lucide-react";
import { version } from "../format";
import { buildPattern, changingParts, splitName } from "../pattern";
import type { Detected, Draft, PatternMatch } from "../types";

interface PatternEditorProps {
  detected: Detected;
  pattern: string;
  avoid: string[];
  /** `null` while it's being worked out. */
  match: PatternMatch | null;
  onChange: (part: Partial<Draft>) => void;
}

/** Which file each version downloads: by clicking the parts of a name that change, or by typing. */
export function PatternEditor({ detected, pattern, avoid, match, onChange }: PatternEditorProps) {
  // The parts come from one name, which stays the same while they're clicked.
  const [name] = useState(() => (match?.picked ?? detected.files.find((file) => file.pattern === pattern)?.name ?? detected.files.find((file) => file.kind)?.name ?? ""));
  const parts = splitName(name);
  const changing = changingParts(parts, pattern);
  const [advanced, setAdvanced] = useState(changing === null);
  const [words, setWords] = useState(avoid.join(", "));
  const typing = advanced || changing === null;
  const toggle = (index: number) => {
    const next = new Set(changing);
    if (!next.delete(index)) next.add(index);
    onChange({ pattern: buildPattern(parts, next) });
  };
  return (
    <div className="pattern">
      <div className="toggle">
        <small>{typing ? `* stands for anything.${changing === null ? " The parts can't show this pattern." : ""}` : "Click the parts that change between versions."}</small>
        <span className="inline"><small>Advanced</small><ToggleSwitch checked={typing} disabled={changing === null} onChange={setAdvanced} ariaLabel="Advanced" /></span>
      </div>
      {typing ? (
        <Input aria-label="Pattern" className="mono" value={pattern} onChange={(event) => { setAdvanced(true); onChange({ pattern: event.target.value }); }} />
      ) : (
        <div className="pattern-parts" role="group" aria-label="Parts of the Name">
          {parts.map((part, index) => (part.word ? <button type="button" key={index} aria-pressed={changing.has(index)} onClick={() => toggle(index)}>{part.text}</button> : <span key={index}>{part.text}</span>))}
        </div>
      )}
      <div className="field">
        <span>Words to Avoid</span>
        <Input
          aria-label="Words to Avoid"
          placeholder="arm64, debug"
          value={words}
          onChange={(event) => {
            setWords(event.target.value);
            onChange({ avoid: event.target.value.toLowerCase().split(/[\s,]+/).filter(Boolean) });
          }}
        />
      </div>
      <div className="field">
        <span>Files in Version {version(detected.tag)}</span>
        <ul className="pattern-files">
          {detected.files.map((file) => {
            const picked = file.name === match?.picked;
            return (
              <li key={file.name} data-picked={picked || undefined}>
                <span>{picked ? <Check size={13} aria-hidden="true" /> : null}</span>
                {file.name}
                <small>{picked ? "Downloaded" : match?.matching.includes(file.name) ? "Also Fits" : file.kind ? "" : "Not Supported Yet"}</small>
              </li>
            );
          })}
        </ul>
        {match && !match.picked ? <small className="error" role="alert">No file matches, so there would be nothing to download.</small> : match && match.matching.length > 1 ? <small className="muted">When several files fit, the one with the shortest name is downloaded.</small> : null}
      </div>
    </div>
  );
}
