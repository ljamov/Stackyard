import { useEffect, useRef, useState } from "react";
import { api, errorText, type Approval } from "../lib/api";
import { useT } from "../lib/i18n";

/** How long Allow has to be held, so a stray click or key can't approve. */
const HOLD_MS = 800;

/**
 * Cards for risky actions an AI tool or a script asked for: changing data in
 * a database, merging or deleting a staging copy, running WP-CLI or tests.
 * Nothing happens until the user holds Allow; the agent can't answer itself.
 */
export function ApprovalCards() {
  const [cards, setCards] = useState<Approval[]>([]);
  useEffect(() => {
    let off: (() => void) | undefined;
    api.waitingApprovals().then(setCards).catch(() => {});
    api
      .onApprovals(
        (a) => setCards((all) => [...all.filter((c) => c.id !== a.id), a]),
        (id) => setCards((all) => all.filter((c) => c.id !== id)),
      )
      .then((stop) => (off = stop))
      .catch(() => {});
    return () => off?.();
  }, []);
  if (cards.length === 0) return null;
  return (
    <div className="approvals" role="region" aria-label="Waiting for your approval">
      {cards.map((c) => (
        <Card key={c.id} card={c} onDone={() => setCards((all) => all.filter((x) => x.id !== c.id))} />
      ))}
    </div>
  );
}

function Card({ card, onDone }: { card: Approval; onDone: () => void }) {
  const t = useT();
  const [holding, setHolding] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const timer = useRef<number | undefined>(undefined);

  async function answer(allow: boolean, minutes?: number) {
    try {
      await api.answerApproval(card.id, allow, minutes);
      onDone();
    } catch (e) {
      setError(errorText(e));
    }
  }
  function startHold() {
    setHolding(true);
    timer.current = window.setTimeout(() => {
      setHolding(false);
      void answer(true);
    }, HOLD_MS);
  }
  function stopHold() {
    setHolding(false);
    window.clearTimeout(timer.current);
  }

  return (
    <div className="approval card stack tight" role="alertdialog" aria-labelledby={`ap-${card.id}`}>
      <strong id={`ap-${card.id}`}>{t("{client} wants to: {title}", { client: card.client, title: t(card.title) })}</strong>
      <pre className="mono small approval-what">{card.summary}</pre>
      <div className="row wrap">
        <button
          type="button"
          className={`btn primary small hold${holding ? " holding" : ""}`}
          onPointerDown={startHold}
          onPointerUp={stopHold}
          onPointerLeave={stopHold}
          onKeyDown={(e) => (e.key === " " || e.key === "Enter") && !e.repeat && startHold()}
          onKeyUp={stopHold}
        >
          {holding ? t("Keep holding…") : t("Hold to allow")}
        </button>
        <button type="button" className="btn small" onClick={() => answer(true, 10)}>
          {t("Allow for 10 minutes")}
        </button>
        <button type="button" className="btn ghost small" onClick={() => answer(false)}>
          {t("Refuse")}
        </button>
      </div>
      {error && <p className="error small">{error}</p>}
    </div>
  );
}
