import { useEffect, useState } from "react";
import { api, errorText, type Site, type SiteCache } from "../lib/api";
import { useT } from "../lib/i18n";
import { useBusy } from "../lib/tabLife";

/** Keep the site's cache in Redis: one click for WordPress and Laravel, lines to copy for the rest. */
export function SiteCacheTab({ site }: { site: Site }) {
  const t = useT();
  const [cache, setCache] = useState<SiteCache | null>(null);
  const [busy, setBusy] = useState(false);
  useBusy(busy);
  const [error, setError] = useState<string | null>(null);
  useEffect(() => {
    api.siteCache(site.domain).then(setCache).catch((e) => setError(errorText(e)));
  }, [site.domain]);
  async function set(on: boolean) {
    setBusy(true);
    setError(null);
    try {
      setCache(await api.setSiteCache(site.domain, on));
    } catch (e) {
      setError(errorText(e));
    } finally {
      setBusy(false);
    }
  }
  if (!cache) return error ? <p role="alert" className="error small">{error}</p> : <p className="muted small">{t("Loading…")}</p>;
  const what =
    cache.kind === "wordpress"
      ? t("WordPress keeps its object cache in Redis, through the Redis Object Cache plugin from wordpress.org. Pages that ask the database the same things again come back faster.")
      : cache.kind === "laravel"
        ? t("Laravel keeps its cache in Redis instead of files or the database. Predis is added with Composer when PHP has no Redis extension.")
        : t("Point the app's cache at Redis with these settings.");
  return (
    <section className="stack" aria-label={t("Cache")}>
      <span className="strong">{t("Redis cache")}</span>
      <p className="muted small">{what}</p>
      {!cache.redis_installed ? (
        <p className="small">{t("Install Redis in Services first, then come back here.")}</p>
      ) : (
        <p className="small">
          {cache.redis_running ? t("Redis is running on port {port}.", { port: cache.port }) : t("Redis is installed and stopped; it starts when the cache is switched on.")}
        </p>
      )}
      {cache.kind !== "other" && (
        <div className="row wrap">
          {cache.on ? (
            <>
              <span className="ok small">{t("This site's cache is in Redis.")}</span>
              <button type="button" className="btn small" disabled={busy} onClick={() => set(false)}>
                {busy ? t("Switching…") : t("Stop using Redis")}
              </button>
            </>
          ) : (
            <button type="button" className="btn" disabled={busy || !cache.redis_installed} onClick={() => set(true)}>
              {busy ? t("Switching…") : t("Use Redis cache")}
            </button>
          )}
        </div>
      )}
      <p className="muted small">{t("Keys start with {prefix}, so sites sharing Redis never mix their entries.", { prefix: cache.prefix })}</p>
      <pre className="mono small problem-detail">{cache.lines.join("\n")}</pre>
      <span className="row">
        <button type="button" className="btn small ghost" onClick={() => void navigator.clipboard?.writeText(cache.lines.join("\n"))}>
          {t("Copy")}
        </button>
      </span>
      {error && (
        <p role="alert" className="error small">
          {error}
        </p>
      )}
    </section>
  );
}
