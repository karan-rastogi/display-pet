import { useCallback, useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import "./SettingsPanel.css";

interface ActiveWindowInfo {
  title: string;
  appName: string;
  processName: string;
  status: "allowed" | "blocked";
}

interface CaptureStatus {
  framesInMemory: number;
  latestFrameBytes: number | null;
  latest: {
    capturedAt: string;
    width: number;
    height: number;
    monitor: string;
    format: string;
  } | null;
  intervalSeconds: number;
}

interface SettingsPanelProps {
  onClose: () => void;
}

export default function SettingsPanel({ onClose }: SettingsPanelProps) {
  const [blacklist, setBlacklist] = useState<string[]>([]);
  const [entry, setEntry] = useState("");
  const [current, setCurrent] = useState<ActiveWindowInfo | null>(null);
  const [status, setStatus] = useState<CaptureStatus | null>(null);
  const [interval, setInterval] = useState(5);
  const [error, setError] = useState<string | null>(null);

  const refreshCurrent = useCallback(() => {
    invoke<ActiveWindowInfo>("get_active_window")
      .then(setCurrent)
      .catch((err) => setError(String(err)));
    invoke<CaptureStatus>("get_capture_status")
      .then((next) => {
        setStatus(next);
        setInterval(next.intervalSeconds);
      })
      .catch((err) => setError(String(err)));
  }, []);

  useEffect(() => {
    invoke<string[]>("get_blacklist")
      .then(setBlacklist)
      .catch((err) => setError(String(err)));
    refreshCurrent();
  }, [refreshCurrent]);

  const handleAdd = useCallback(
    async (value: string) => {
      setError(null);
      try {
        setBlacklist(await invoke<string[]>("add_blacklist_entry", { entry: value }));
        setEntry("");
        refreshCurrent();
      } catch (err) {
        setError(String(err));
      }
    },
    [refreshCurrent]
  );

  const handleRemove = useCallback(
    async (value: string) => {
      setError(null);
      try {
        setBlacklist(await invoke<string[]>("remove_blacklist_entry", { entry: value }));
        refreshCurrent();
      } catch (err) {
        setError(String(err));
      }
    },
    [refreshCurrent]
  );

  const handleAddCurrent = useCallback(async () => {
    setError(null);
    try {
      setBlacklist(await invoke<string[]>("add_current_window_to_blacklist"));
      refreshCurrent();
    } catch (err) {
      setError(String(err));
    }
  }, [refreshCurrent]);

  const handleIntervalChange = useCallback(async (seconds: number) => {
    setError(null);
    try {
      const saved = await invoke<number>("set_capture_interval", { seconds });
      setInterval(saved);
      setStatus((prev) => (prev ? { ...prev, intervalSeconds: saved } : prev));
    } catch (err) {
      setError(String(err));
    }
  }, []);

  return (
    <div className="settings-overlay" role="dialog" aria-modal="true" aria-labelledby="settings-title">
      <div className="settings-card">
        <header className="settings-header">
          <h1 id="settings-title">Blocked Apps</h1>
          <button type="button" className="icon-button" onClick={onClose} aria-label="Close settings">
            ×
          </button>
        </header>

        <p className="settings-hint">
          Capture is skipped when a listed app is in the foreground. Match is
          case-insensitive on the window title, app name, or process name.
        </p>

        <div className="settings-capture">
          <label className="settings-interval">
            <span className="settings-label">Capture every (seconds)</span>
            <input
              type="number"
              min={1}
              max={3600}
              className="settings-input settings-input-number"
              value={interval}
              onChange={(event) => setInterval(Number(event.target.value) || 1)}
              onBlur={() => handleIntervalChange(interval)}
            />
          </label>
          <span className="settings-capture-note">
            {status && status.latest
              ? `${status.framesInMemory} frame(s) in memory · last ${status.latest.width}×${status.latest.height}`
              : "No frames held in memory yet"}
          </span>
        </div>

        <div className="settings-current">
          <span className="settings-label">Active window</span>
          <span className="settings-current-value">
            {current && current.processName
              ? `${current.processName} — ${current.title || "(untitled)"}`
              : "No active window detected"}
          </span>
          {current && current.processName && (
            <span className={`status-pill status-${current.status}`}>{current.status}</span>
          )}
          <button
            type="button"
            className="secondary-button"
            onClick={handleAddCurrent}
            disabled={!current || !current.processName}
          >
            Block current app
          </button>
        </div>

        <form
          className="settings-add"
          onSubmit={(event) => {
            event.preventDefault();
            if (entry.trim()) {
              handleAdd(entry.trim());
            }
          }}
        >
          <input
            type="text"
            className="settings-input"
            placeholder="e.g. chrome.exe or YouTube"
            value={entry}
            onChange={(event) => setEntry(event.target.value)}
          />
          <button type="submit" className="primary-button" disabled={!entry.trim()}>
            Add
          </button>
        </form>

        {error && <p className="settings-error">{error}</p>}

        {blacklist.length === 0 ? (
          <p className="settings-empty">No blocked apps yet.</p>
        ) : (
          <ul className="settings-list">
            {blacklist.map((item) => (
              <li key={item} className="settings-item">
                <span className="settings-item-name">{item}</span>
                <button
                  type="button"
                  className="icon-button"
                  onClick={() => handleRemove(item)}
                  aria-label={`Remove ${item}`}
                >
                  ×
                </button>
              </li>
            ))}
          </ul>
        )}
      </div>
    </div>
  );
}
