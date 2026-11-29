/**
 * Asked before files that usually hold passwords or keys go to a server:
 * send them anyway, untick them, or go back.
 */
export function SecretWarning({
  files,
  verb,
  onSend,
  onUntick,
  onCancel,
}: {
  files: string[];
  /** "upload" or "push". */
  verb: string;
  onSend: () => void;
  onUntick: () => void;
  onCancel: () => void;
}) {
  const shown = files.slice(0, 8);
  return (
    <div className="card stack tight secret-warning" role="alertdialog" aria-label="Files that may hold passwords">
      <p className="warn small">
        {files.length === 1 ? "This file usually holds" : `These ${files.length} files usually hold`} passwords, keys or a
        database dump. Anyone who can read the server's folder could read {files.length === 1 ? "it" : "them"}.
      </p>
      <ul className="small mono plain-list">
        {shown.map((f) => (
          <li key={f}>{f}</li>
        ))}
        {files.length > shown.length && <li className="muted">and {files.length - shown.length} more</li>}
      </ul>
      <div className="row wrap">
        <button type="button" className="btn small primary" onClick={onUntick}>
          Untick {files.length === 1 ? "it" : "them"} and {verb} the rest
        </button>
        <button type="button" className="btn small danger" onClick={onSend}>
          {verb[0].toUpperCase() + verb.slice(1)} {files.length === 1 ? "it" : "them"} too
        </button>
        <button type="button" className="btn small ghost" onClick={onCancel}>
          Go back
        </button>
      </div>
    </div>
  );
}
