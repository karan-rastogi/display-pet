import { useCallback, useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import ConsentModal from "./ConsentModal";
import SettingsPanel from "./SettingsPanel";
import "./App.css";

type CaptureState = "active" | "paused";

interface Config {
  has_consented: boolean;
  blacklist: string[];
}

export default function App() {
  const [captureState, setCaptureState] = useState<CaptureState>("active");
  const [loading, setLoading] = useState(true);
  const [consented, setConsented] = useState(false);
  const [submitting, setSubmitting] = useState(false);
  const [settingsOpen, setSettingsOpen] = useState(false);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    invoke<Config>("get_consent")
      .then((config) => setConsented(config.has_consented))
      .catch((err) => setError(String(err)))
      .finally(() => setLoading(false));
  }, []);

  useEffect(() => {
    const unlisten = listen<CaptureState>("capture-state-changed", (event) => {
      setCaptureState(event.payload);
    });

    return () => {
      unlisten.then((fn) => fn());
    };
  }, []);

  const handleAccept = useCallback(async () => {
    setSubmitting(true);
    setError(null);
    try {
      const config = await invoke<Config>("record_consent");
      setConsented(config.has_consented);
    } catch (err) {
      setError(String(err));
    } finally {
      setSubmitting(false);
    }
  }, []);

  const openSettings = useCallback(async (expanded: boolean) => {
    try {
      await invoke("set_pet_window_expanded", { expanded });
      setSettingsOpen(expanded);
    } catch (err) {
      setError(String(err));
    }
  }, []);

  if (loading) {
    return null;
  }

  if (!consented) {
    return (
      <ConsentModal
        onAccept={handleAccept}
        submitting={submitting}
        error={error}
      />
    );
  }

  if (settingsOpen) {
    return <SettingsPanel onClose={() => openSettings(false)} />;
  }

  return (
    <div className="pet-stage">
      <div className="pet" data-tauri-drag-region>
        <span className="pet-emoji" data-tauri-drag-region>
          {captureState === "active" ? "🐾" : "😴"}
        </span>
      </div>
      <button
        type="button"
        className="pet-settings-button"
        onClick={() => openSettings(true)}
        aria-label="Manage blocked apps"
        title="Manage blocked apps"
      >
        ⚙
      </button>
    </div>
  );
}
