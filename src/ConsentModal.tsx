import "./ConsentModal.css";

interface ConsentModalProps {
  onAccept: () => void | Promise<void>;
  submitting: boolean;
  error: string | null;
}

export default function ConsentModal({
  onAccept,
  submitting,
  error,
}: ConsentModalProps) {
  return (
    <div className="consent-overlay" role="dialog" aria-modal="true" aria-labelledby="consent-title">
      <div className="consent-card">
        <h1 id="consent-title" className="consent-title">
          Before Capture Starts
        </h1>
        <p className="consent-text">
          Local processing only, raw screenshots are discarded, data is
          encrypted.
        </p>
        {error && <p className="consent-error">{error}</p>}
        <button
          type="button"
          className="consent-button"
          onClick={onAccept}
          disabled={submitting}
        >
          I Understand and Enable Capture
        </button>
      </div>
    </div>
  );
}
