import { useEffect, useState } from "react";
import { api, errorText, type AiModel, type AiModelProgress } from "../lib/api";
import { useT } from "../lib/i18n";
import { Progress } from "./Progress";

const SUGGESTED = ["qwen2.5-coder:7b", "llama3.2:3b", "gemma3:4b", "nomic-embed-text"];

function gb(bytes: number) {
  return bytes >= 1e9 ? `${(bytes / 1e9).toFixed(1)} GB` : `${Math.round(bytes / 1e6)} MB`;
}

/** Ollama's models: what is downloaded, download another, remove one. */
export function AiModels({ running }: { running: boolean }) {
  const t = useT();
  const [models, setModels] = useState<AiModel[] | null>(null);
  const [name, setName] = useState("");
  const [pulling, setPulling] = useState<AiModelProgress | null>(null);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    if (!running) return;
    let live = true;
    api
      .aiModels()
      .then((m) => live && setModels(m))
      .catch((e) => live && setError(errorText(e)));
    return () => {
      live = false;
    };
  }, [running]);

  useEffect(() => {
    let off: (() => void) | undefined;
    let live = true;
    void api.onAiModelProgress((p) => setPulling(p)).then((u) => (live ? (off = u) : u()));
    return () => {
      live = false;
      off?.();
    };
  }, []);

  async function pull(model: string) {
    const clean = model.trim();
    if (!clean) return;
    setError(null);
    setPulling({ name: clean, status: "starting" });
    try {
      setModels(await api.aiModelPull(clean));
      setName("");
    } catch (e) {
      setError(errorText(e));
    } finally {
      setPulling(null);
    }
  }

  async function remove(model: string) {
    setError(null);
    try {
      setModels(await api.aiModelRemove(model));
    } catch (e) {
      setError(errorText(e));
    }
  }

  const percent =
    pulling?.total && pulling.completed != null ? Math.min(100, Math.floor((pulling.completed * 100) / pulling.total)) : null;

  return (
    <section className="card stack" aria-labelledby="ai-models">
      <h2 id="ai-models">{t("Models")}</h2>
      {!running ? (
        <p className="muted">{t("Start Ollama to see and download models.")}</p>
      ) : (
        <>
          {models && models.length === 0 && <p className="muted">{t("No models yet. Download one below.")}</p>}
          {models && models.length > 0 && (
            <ul className="ai-model-list">
              {models.map((m) => (
                <li key={m.name}>
                  <span className="mono grow">{m.name}</span>
                  <span className="muted small">{gb(m.size)}</span>
                  <button type="button" className="btn small ghost" disabled={!!pulling} onClick={() => void remove(m.name)}>
                    {t("Remove")}
                  </button>
                </li>
              ))}
            </ul>
          )}
          <form
            className="row wrap bottom"
            onSubmit={(e) => {
              e.preventDefault();
              void pull(name);
            }}
          >
            <div className="field grow">
              <label htmlFor="ai-model-name">{t("Download a model")}</label>
              <input
                id="ai-model-name"
                className="mono"
                placeholder="qwen2.5-coder:7b"
                value={name}
                disabled={!!pulling}
                onChange={(e) => setName(e.target.value)}
              />
            </div>
            <button type="submit" className="btn primary" disabled={!!pulling || !name.trim()}>
              {t("Download")}
            </button>
          </form>
          <p className="muted small">
            {t("Try:")}{" "}
            {SUGGESTED.map((s, i) => (
              <span key={s}>
                {i > 0 && ", "}
                <button type="button" className="link mono" disabled={!!pulling} onClick={() => setName(s)}>
                  {s}
                </button>
              </span>
            ))}
            . {t("Names are listed at ollama.com/library. Apps and AI tools use them at the address above.")}
          </p>
          {pulling && (
            <Progress
              label={pulling.name}
              state={{
                text: `${pulling.name}: ${pulling.status}${pulling.total ? ` · ${gb(pulling.completed ?? 0)} of ${gb(pulling.total)}` : ""}`,
                percent,
              }}
            />
          )}
        </>
      )}
      {error && (
        <p className="error" role="alert">
          {error}
        </p>
      )}
    </section>
  );
}
