import { useEffect, useState } from "react";
import {
  api,
  errorText,
  type PhpChange,
  type PhpSettings as Settings,
} from "../lib/api";
import { useT } from "../lib/i18n";

const LIMIT_LABELS: Record<string, string> = {
  memory_limit: "Memory limit",
  upload_max_filesize: "Largest upload",
  post_max_size: "Largest form post",
  max_execution_time: "Time limit (seconds)",
  max_input_time: "Input time limit (seconds)",
  max_input_vars: "Most form fields",
  display_errors: "Show errors",
};

/**
 * One PHP version's settings: limits, OPcache, extensions and Xdebug, saved
 * to its php.ini. Each change restarts that PHP so the next page uses it.
 */
export function PhpSettings({ version }: { version: string }) {
  const t = useT();
  const [s, setS] = useState<Settings | null>(null);
  const [draft, setDraft] = useState<Record<string, string>>({});
  const [saving, setSaving] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [filter, setFilter] = useState("");

  useEffect(() => {
    api
      .phpSettings(version)
      .then(setS)
      .catch((e) => setError(errorText(e)));
  }, [version]);

  async function change(c: PhpChange) {
    setSaving(true);
    setError(null);
    try {
      setS(await api.setPhpSetting(version, c));
    } catch (e) {
      setError(errorText(e));
    } finally {
      setSaving(false);
    }
  }

  async function addXdebug() {
    const [file] = await api.pickFiles(
      t("Pick the Xdebug DLL for PHP {version}", { version }),
      undefined,
      false,
    );
    if (!file) return;
    try {
      setS(await api.addXdebug(version, file));
    } catch (e) {
      setError(errorText(e));
    }
  }

  if (!s)
    return error ? (
      <p className="error small">{error}</p>
    ) : (
      <p className="muted small">{t("Loading…")}</p>
    );
  const shown = s.extensions.filter((e) =>
    e.name.includes(filter.trim().toLowerCase()),
  );

  return (
    <div className="php-settings stack">
      <p className="muted small">
        {t("Saved to")} <span className="mono">{s.ini}</span>.{" "}
        {t("Each change restarts PHP {version}.", { version })}
      </p>

      <div className="php-limits">
        {s.limits.map((l) => (
          <div className="field" key={l.key}>
            <label htmlFor={`php-${version}-${l.key}`}>
              {t(LIMIT_LABELS[l.key] ?? l.key)}{" "}
              <span className="mono muted small">{l.key}</span>
            </label>
            <input
              id={`php-${version}-${l.key}`}
              className="mono"
              value={draft[l.key] ?? l.value}
              placeholder={t("PHP's default")}
              disabled={saving}
              onChange={(e) =>
                setDraft((d) => ({ ...d, [l.key]: e.target.value }))
              }
              onBlur={() => {
                const value = draft[l.key];
                if (
                  value !== undefined &&
                  value !== l.value &&
                  value.trim() !== ""
                )
                  void change({ kind: "limit", key: l.key, value });
                setDraft((d) => {
                  const { [l.key]: _, ...rest } = d;
                  return rest;
                });
              }}
            />
          </div>
        ))}
      </div>

      <label className="row centered">
        <input
          type="checkbox"
          checked={s.opcache}
          disabled={saving}
          onChange={(e) => change({ kind: "opcache", on: e.target.checked })}
        />
        <span>
          {t("OPcache (much faster pages; turn off only to rule it out)")}
        </span>
      </label>

      <section className="stack tight" aria-label={t("Xdebug")}>
        <h3>{t("Xdebug")}</h3>
        {s.xdebug.installed ? (
          <>
            <label className="row centered">
              <input
                type="checkbox"
                checked={s.xdebug.on}
                disabled={saving}
                onChange={(e) =>
                  change({
                    kind: "xdebug",
                    on: e.target.checked,
                    mode: s.xdebug.mode,
                  })
                }
              />
              <span>{t("Xdebug on (pages are slower while it is on)")}</span>
            </label>
            {s.xdebug.on && (
              <div className="field narrow">
                <label htmlFor={`xd-mode-${version}`}>{t("Mode")}</label>
                <select
                  id={`xd-mode-${version}`}
                  value={s.xdebug.mode}
                  disabled={saving}
                  onChange={(e) =>
                    change({ kind: "xdebug", on: true, mode: e.target.value })
                  }
                >
                  <option value="debug">{t("Step debugging")}</option>
                  <option value="debug,develop">
                    {t("Step debugging and better error pages")}
                  </option>
                  <option value="develop">
                    {t("Better error pages only")}
                  </option>
                  <option value="profile">{t("Profiling")}</option>
                  <option value="coverage">{t("Code coverage")}</option>
                </select>
              </div>
            )}
            <details>
              <summary>{t("Set up your editor")}</summary>
              <ol className="small">
                <li>
                  {t(
                    'VS Code: install the PHP Debug extension, open the site\'s folder, add a launch configuration "Listen for Xdebug" on port {port}, and press F5.',
                    { port: s.xdebug.port },
                  )}
                </li>
                <li>
                  {t(
                    'PhpStorm: Settings › PHP › Debug, Xdebug port {port}; then click "Start listening for PHP Debug Connections".',
                    { port: s.xdebug.port },
                  )}
                </li>
                <li>
                  {t(
                    "Start a debug session from the browser with the Xdebug helper extension, or add ?XDEBUG_TRIGGER=1 to the address.",
                  )}
                </li>
              </ol>
            </details>
          </>
        ) : (
          <>
            <p className="muted small">
              {t(
                "PHP for Windows comes without Xdebug. Download the DLL for PHP {version}, NTS, x64 from xdebug.org, then add it here.",
                { version },
              )}
            </p>
            <div className="row wrap">
              <button
                type="button"
                className="btn small"
                onClick={() =>
                  void api
                    .openLink("https://xdebug.org/download#releases")
                    .catch(() => {})
                }
              >
                {t("Open xdebug.org downloads")}
              </button>
              <button type="button" className="btn small" onClick={addXdebug}>
                {t("Add the Xdebug DLL…")}
              </button>
            </div>
          </>
        )}
      </section>

      {s.extensions.length > 0 && (
        <section className="stack tight" aria-label={t("Extensions")}>
          <div className="row between centered">
            <h3>{t("Extensions")}</h3>
            <input
              className="narrow"
              placeholder={t("Filter")}
              value={filter}
              onChange={(e) => setFilter(e.target.value)}
              aria-label={t("Filter extensions")}
            />
          </div>
          <div className="php-extensions">
            {shown.map((x) => (
              <label key={x.name} className="row centered small mono">
                <input
                  type="checkbox"
                  checked={x.on}
                  disabled={saving}
                  onChange={(e) =>
                    change({
                      kind: "extension",
                      name: x.name,
                      on: e.target.checked,
                    })
                  }
                />
                <span>{x.name}</span>
              </label>
            ))}
          </div>
        </section>
      )}
      {error && <p className="error small">{error}</p>}
    </div>
  );
}
