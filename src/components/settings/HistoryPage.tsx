import { useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { Clock, Loader2 } from "lucide-react";
import { Separator } from "@/components/ui/separator";
import { Switch } from "@/components/ui/switch";
import { HISTORY_LOCATION_NOTE, SectionCard, SettingRow } from "./shared";

interface Props {
  saveHistory: boolean;
  onSaveHistoryChange: (enabled: boolean) => void;
}

export default function HistoryPage({ saveHistory, onSaveHistoryChange }: Props) {
  const [opening, setOpening] = useState(false);
  const [openError, setOpenError] = useState<string | null>(null);

  const openHistory = async () => {
    setOpening(true);
    setOpenError(null);
    try {
      await invoke("open_history_window");
    } catch (e) {
      setOpenError(String(e));
    } finally {
      setOpening(false);
    }
  };

  return (
    <div className="space-y-4">
      <SectionCard title="Recording" icon={<Clock size={14} />}>
        <SettingRow
          label="Save History"
          description="Save transcriptions and audio recordings to disk"
          note={HISTORY_LOCATION_NOTE}
        >
          <Switch checked={saveHistory} onCheckedChange={onSaveHistoryChange} />
        </SettingRow>
        <Separator />
        <SettingRow
          label="Your recordings"
          description={openError
            ? <span className="text-destructive">Could not open history: {openError}</span>
            : "Search, copy and delete saved recordings"}
        >
          <button
            onClick={openHistory}
            disabled={opening}
            className="flex items-center gap-1 px-2.5 py-1 text-xs rounded-md bg-secondary border border-border hover:bg-accent text-foreground transition-colors disabled:opacity-50"
          >
            {opening && <Loader2 size={11} className="animate-spin" />}
            Open History
          </button>
        </SettingRow>
      </SectionCard>
    </div>
  );
}
