import { useEffect, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import "./App.css";

type CaptureState = "active" | "paused";

export default function App() {
  const [captureState, setCaptureState] = useState<CaptureState>("active");

  useEffect(() => {
    const unlisten = listen<CaptureState>("capture-state-changed", (event) => {
      setCaptureState(event.payload);
    });

    return () => {
      unlisten.then((fn) => fn());
    };
  }, []);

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
