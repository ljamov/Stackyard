import { useCallback, useEffect, useState } from "react";
import { api, errorText, type ProjectFileView, type Site } from "../lib/api";
import { useT } from "../lib/i18n";

/** stackyard.toml in the project folder: apply it, or save this site's settings into it. */
export function ProjectFileCard({ site, onApplied }: { site: Site; onApplied: () => void }) {
  const t = useT();
  const [file, setFile] = useState<ProjectFileView | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [done, setDone] = useState<string[] | null>(null);

  const load = useCallback(() => {
    api
      .projectFile(site.domain)
      .then(setFile)
      .catch((e) => setError(errorText(e)));
  }, [site.domain]);
  useEffect(load, [load]);

  async function run(work: () => Promise<void>) {
    setBusy(true);
    try {
      await work();
      setError(null);
    } catch (e) {
      setError(errorText(e));
    } finally {
      setBusy(false);
    }
  }

  if (!file || file.parked) return null;
  const pending = file.changes.length > 0 || file.services.length > 0;
  return (
    <section className="stack project-file" aria-label="stackyard.toml">
      <div className="row wrap">
        <span className="strong">{t("Project file")}</span>
        <code className="mono small muted">stackyard.toml</code>
      </div>
      <p className="muted small">
        {file.exists
          ? t("This project has its own Stackyard settings in stackyard.toml. Keep it in Git so others get the same versions, variables, workers and services.")
          : t("Save these settings as stackyard.toml in the project folder, so they travel with the code. Variables that look like passwords are left out.")}
      </p>
      {file.problem && (
        <p role="alert" className="error small">
          {file.problem}
        </p>
      )}
      {file.exists && !file.problem && pending && (
        <ul className="small project-file-changes">
          {file.changes.map((c) => (
            <li key={c}>{c}</li>
          ))}
          {file.services.map((s) => (
            <li key={s}>{t("start {service}", { service: s })}</li>
          ))}
        </ul>
      )}
      {file.exists && !file.problem && !pending && <p className="small">{t("The site matches the file.")}</p>}
      <div className="row wrap">
        {file.exists && pending && !file.problem && (
          <button
            type="button"
            className="btn primary small"
            disabled={busy}
            onClick={() =>
              run(async () => {
                setDone(await api.applyProjectFile(site.domain));
                load();
                onApplied();
              })
            }
          >
            {t("Apply")}
          </button>
        )}
        <button
          type="button"
          className="btn small"
          disabled={busy}
          onClick={() =>
            run(async () => {
              setFile(await api.saveProjectFile(site.domain));
              setDone(null);
            })
          }
        >
          {file.exists ? t("Save these settings over it") : t("Save as stackyard.toml")}
        </button>
      </div>
      {done && done.length > 0 && <p className="small muted">{t("Done: {list}", { list: done.join(", ") })}</p>}
      {error && (
        <p role="alert" className="error small">
          {error}
        </p>
      )}
    </section>
  );
}
