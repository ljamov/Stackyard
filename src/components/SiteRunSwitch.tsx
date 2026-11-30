import { useEffect, useState } from "react";
import { api, errorText, type Site } from "../lib/api";
import { useT } from "../lib/i18n";
import { useActive } from "../lib/tabLife";
import { Icon } from "./Icon";

/** One Start/Stop for a site: its database, the web server and its own processes. */
export function SiteRunSwitch({ site, onError }: { site: Site; onError: (message: string | null) => void }) {
  const t = useT();
  const shown = useActive();
  const [running, setRunning] = useState<boolean | null>(null);
  const [busy, setBusy] = useState(false);
  useEffect(() => {
    if (!shown) return;
    let alive = true;
    const look = () => api.siteRunning(site.domain).then((r) => alive && setRunning(r)).catch(() => {});
    look();
    const timer = window.setInterval(look, 5000);
    return () => {
      alive = false;
      window.clearInterval(timer);
    };
  }, [site.domain, shown]);
  if (running === null) return null;
  return (
    <button
      type="button"
      className="btn"
      disabled={busy}
      title={running ? t("Stop what runs only for this site; other sites keep running") : t("Start this site's database, the web server and its own processes")}
      onClick={async () => {
        setBusy(true);
        try {
          setRunning(await api.setSiteRunning(site.domain, !running));
          onError(null);
        } catch (e) {
          onError(errorText(e));
        } finally {
          setBusy(false);
        }
      }}
    >
      <Icon name={running ? "stop" : "play"} />
      {busy ? (running ? t("Stopping…") : t("Starting…")) : running ? t("Stop site") : t("Start site")}
    </button>
  );
}
