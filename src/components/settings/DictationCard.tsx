import { useState } from "react";
import { ArrowRight, TextCursorInput, X } from "lucide-react";
import { Switch } from "@/components/ui/switch";
import { SectionCard, SettingRow } from "./shared";

interface Props {
  enabled: boolean;
  corrections: [string, string][];
  /** Whisper is selected with auto-detect, which is unreliable on short phrases. */
  needsLanguage: boolean;
  usesWhisper: boolean;
  /** Set when the Compact model suits the selected language and is not in use. */
  compact: "ready" | "missing" | null;
  onUseCompact: () => void;
  saveHistory: boolean;
  /** History is turned off for all recordings. */
  historyDisabled: boolean;
  onSaveHistoryChange: (enabled: boolean) => void;
  onEnabledChange: (enabled: boolean) => void;
  onCorrectionsChange: (corrections: [string, string][]) => void;
}

const INPUT_CLASS =
  "flex-1 min-w-0 h-7 px-2 text-xs rounded-md border border-border bg-background text-foreground placeholder:text-muted-foreground focus:outline-none focus:ring-1 focus:ring-ring";

export default function DictationCard({
  enabled, corrections, needsLanguage, usesWhisper, compact,
  onUseCompact, saveHistory, historyDisabled, onSaveHistoryChange, onEnabledChange, onCorrectionsChange,
}: Props) {
  const [heard, setHeard] = useState("");
  const [written, setWritten] = useState("");
  const canAdd = heard.trim() !== "" && written.trim() !== "";

  const add = () => {
    if (!canAdd) return;
    const key = heard.trim();
    const others = corrections.filter(([h]) => h.toLowerCase() !== key.toLowerCase());
    onCorrectionsChange([...others, [key, written.trim()]]);
    setHeard("");
    setWritten("");
  };

  const onKeyDown = (e: React.KeyboardEvent) => {
    if (e.key === "Enter") { e.preventDefault(); add(); }
  };

  return (
    <SectionCard title="Continuous Dictation" icon={<TextCursorInput size={14} />}>
      <SettingRow
        label="Insert text while you speak"
        description="Each phrase appears at the cursor when you pause"
        note={'Between pauses, say "novi red" (new line), "novi pasus" (new paragraph), "tačka" (full stop) or "zarez" (comma)'}
      >
        <Switch checked={enabled} onCheckedChange={onEnabledChange} />
      </SettingRow>

      {enabled && needsLanguage && (
        <p className="pb-3 -mt-1 text-xs text-destructive">
          Select a language under Transcription first. Whisper cannot detect it reliably from short phrases.
        </p>
      )}

      {enabled && usesWhisper && (
        <div className="flex items-center gap-3 pb-3 -mt-1">
          <p className="flex-1 text-xs text-muted-foreground">
            Whisper makes more mistakes when it only hears short phrases.
            {compact && " For Croatian or Bosnian, use Croatian/Bosnian Compact."}
          </p>
          {compact && (
            <button
              onClick={onUseCompact}
              className="shrink-0 h-7 px-2.5 text-xs rounded-md bg-secondary border border-border hover:bg-accent text-foreground transition-colors"
            >
              {compact === "ready" ? "Use Compact" : "Go to download"}
            </button>
          )}
        </div>
      )}

      {enabled && (
        <SettingRow
          label="Save dictations to history"
          description={historyDisabled
            ? "Turn on Save History under History first"
            : "Saves the text and audio on this computer, like other recordings"}
        >
          <Switch
            checked={saveHistory && !historyDisabled}
            disabled={historyDisabled}
            onCheckedChange={onSaveHistoryChange}
          />
        </SettingRow>
      )}

      {enabled && (
        <div className="pb-4 pt-1 space-y-2">
          <p className="text-xs text-muted-foreground">
            Corrections: replace what AudioShift hears with what you want written, such as drug names.
          </p>
          {corrections.map(([from, to]) => (
            <div key={from} className="flex items-center gap-2 text-xs text-foreground">
              <span className="text-muted-foreground">{from}</span>
              <ArrowRight size={12} className="text-muted-foreground shrink-0" />
              <span>{to}</span>
              <button
                onClick={() => onCorrectionsChange(corrections.filter(([h]) => h !== from))}
                aria-label={`Remove ${from}`}
                className="text-muted-foreground hover:text-foreground transition-colors"
              >
                <X size={12} />
              </button>
            </div>
          ))}
          <div className="flex items-center gap-2">
            <input value={heard} onChange={(e) => setHeard(e.target.value)} onKeyDown={onKeyDown}
              placeholder="Heard" className={INPUT_CLASS} />
            <ArrowRight size={12} className="text-muted-foreground shrink-0" />
            <input value={written} onChange={(e) => setWritten(e.target.value)} onKeyDown={onKeyDown}
              placeholder="Written" className={INPUT_CLASS} />
            <button
              onClick={add}
              disabled={!canAdd}
              className="h-7 px-2.5 text-xs rounded-md bg-secondary border border-border hover:bg-accent text-muted-foreground transition-colors disabled:opacity-50"
            >
              Add
            </button>
          </div>
        </div>
      )}
    </SectionCard>
  );
}
