import { useEffect, useState } from "react";
import { api, errorText } from "../lib/api";
import { useT } from "../lib/i18n";

/**
 * One set of rules for AI coding tools, kept in Stackyard and copied into
 * Stackyard's part of each site's AGENTS.md (CLAUDE.md loads it for Claude
 * Code), so Claude Code, Codex and the rest follow them in every project.
 */
export function AiRules() {
  const t = useT();
  const [text, setText] = useState("");
  const [saved, setSaved] = useState("");
  const [busy, setBusy] = useState(false);
  const [note, setNote] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    let live = true;
    api
      .aiRules()
      .then((r) => {
        if (!live) return;
        setText(r);
        setSaved(r);
      })
      .catch((e) => live && setError(errorText(e)));
    return () => {
      live = false;
    };
  }, []);

  async function save(apply: boolean) {
    setBusy(true);
    setError(null);
    setNote(null);
    try {
      const sites = await api.aiRulesSave(text, apply);
      const clean = text.trim() ? `${text.trim()}\n` : "";
      setText(clean);
      setSaved(clean);
      setNote(
        sites === 0
          ? t("Saved. No site has an AGENTS.md from Stackyard yet: use Copy into every site.")
          : sites === 1
            ? t("Saved and copied into 1 site.")
            : t("Saved and copied into {n} sites.").replace("{n}", String(sites)),
      );
    } catch (e) {
      setError(errorText(e));
    } finally {
      setBusy(false);
    }
  }

  return (
    <section aria-labelledby="ai-rules" className="card stack">
      <h2 id="ai-rules">{t("Rules for every project")}</h2>
      <p className="muted small">
        {t(
          "Write your rules once (code style, what not to touch, how to test). Stackyard puts them in each site's AGENTS.md, and CLAUDE.md loads that file, so Claude Code, Codex and other tools follow them everywhere. Your own text in those files is left as it is.",
        )}
      </p>
      <textarea
        aria-label={t("Rules for every project")}
        className="mono ai-rules-text"
        rows={7}
        spellCheck={false}
        placeholder={t("For example: Use tabs. Write a test for every bug fix. Never edit vendor/.")}
        value={text}
        onChange={(e) => {
          setText(e.target.value);
          setNote(null);
        }}
      />
      <div className="row wrap">
        <button type="button" className="btn primary" disabled={busy || text === saved} onClick={() => void save(false)}>
          {t("Save")}
        </button>
        <button type="button" className="btn" disabled={busy} onClick={() => void save(true)}>
          {busy ? t("Copying…") : t("Save and copy into every site")}
        </button>
        {note && <span className="muted small" role="status">{note}</span>}
      </div>
      {error && (
        <p className="error" role="alert">
          {error}
        </p>
      )}
    </section>
  );
}
