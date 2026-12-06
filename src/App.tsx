import { useCallback, useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import ConsentModal from "./ConsentModal";
import "./App.css";

type CaptureState = "active" | "paused";

interface Config {
  has_consented: boolean;
}

export default function App() {
  const [captureState, setCaptureState] = useState<CaptureState>("active");
  const [loading, setLoading] = useState(true);
  const [consented, setConsented] = useState(false);
  const [submitting, setSubmitting] = useState(false);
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

  return (
    <div className="pet-stage">
      <div className="pet" data-tauri-drag-region>
        <span className="pet-emoji" data-tauri-drag-region>
          {captureState === "active" ? "🐾" : "😴"}
        </span>
      </div>
    </div>
  );
}
