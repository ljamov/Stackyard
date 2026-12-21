import { useEffect, useMemo, useState } from "react";
import { api, errorText, type AiSpend as Spend, type AiTokens } from "../lib/api";
import { useT } from "../lib/i18n";

const PERIODS = [7, 30, 90];

function money(n: number) {
  if (n > 0 && n < 0.01) return "<$0.01";
  return `$${n.toFixed(2)}`;
}

function count(n: number) {
  if (n >= 1e9) return `${(n / 1e9).toFixed(1)}B`;
  if (n >= 1e6) return `${(n / 1e6).toFixed(1)}M`;
  if (n >= 1e3) return `${(n / 1e3).toFixed(0)}k`;
  return String(n);
}

const total = (t: AiTokens) => t.input + t.output + t.cache_write + t.cache_read;
const toolName = (tool: string) => (tool === "codex" ? "Codex" : "Claude Code");

/**
 * What AI coding tools cost, per site: tokens and list-price cost of
 * Claude Code and Codex, read from their own logs on this computer when
 * the card opens. Nothing is sent anywhere.
 */
export function AiSpend() {
  const t = useT();
  const [days, setDays] = useState(30);
  const [open, setOpen] = useState<string | null>(null);
  const [data, setData] = useState<Spend | null>(null);
  const [error, setError] = useState<string | null>(null);
  useEffect(() => {
    let current = true;
    setData(null);
    setError(null);
    api.aiSpend(days).then(
      (d) => current && setData(d),
      (e) => current && setError(errorText(e)),
    );
    return () => {
      current = false;
    };
  }, [days]);

  // One line per site (or folder outside a site), its models inside.
  const groups = useMemo(() => {
    const map = new Map<string, { label: string; site: boolean; cost: number; tokens: number; sessions: number; rows: Spend["rows"] }>();
    for (const r of data?.rows ?? []) {
      const key = r.site ?? r.folder;
      const g = map.get(key) ?? { label: key, site: r.site !== null, cost: 0, tokens: 0, sessions: 0, rows: [] };
      g.cost += r.cost ?? 0;
      g.tokens += total(r.tokens);
      g.sessions += r.sessions;
      g.rows.push(r);
      map.set(key, g);
    }
    return [...map.values()].sort((a, b) => b.cost - a.cost || b.tokens - a.tokens);
  }, [data]);
  const peak = Math.max(0.0001, ...(data?.per_day ?? []).map((d) => d.cost));

  return (
    <section className="card stack" aria-labelledby="ai-spend-h">
      <div className="row wrap between centered">
        <h2 id="ai-spend-h">{t("AI usage and cost")}</h2>
        <div className="row" role="group" aria-label={t("Period")}>
          {PERIODS.map((d) => (
            <button
              key={d}
              type="button"
              className={`btn small ${d === days ? "primary" : "ghost"}`}
              aria-pressed={d === days}
              onClick={() => setDays(d)}
            >
              {t("{n} days", { n: d })}
            </button>
          ))}
        </div>
      </div>
      {error && (
        <p className="error small" role="alert">
          {error}
        </p>
      )}
      {!data && !error && <p className="muted small">{t("Reading the logs…")}</p>}
      {data && data.rows.length === 0 && (
        <p className="muted small">{t("No Claude Code or Codex work in this period. Their logs on this computer are read when this card opens.")}</p>
      )}
      {data && data.rows.length > 0 && (
        <>
          <div className="spend-totals">
            <div>
              <span className="muted small spend-label">{t("Cost at API prices")}</span>
              <strong className="spend-big">{money(data.cost)}</strong>
            </div>
            <div>
              <span className="muted small spend-label">{t("Tokens")}</span>
              <strong className="spend-big">{count(total(data.tokens))}</strong>
              <span className="muted small spend-label">
                {t("{share}% from cache", {
                  share: Math.round((data.tokens.cache_read / Math.max(1, total(data.tokens))) * 100),
                })}
              </span>
            </div>
            <div>
              <span className="muted small spend-label">{t("Sessions")}</span>
              <strong className="spend-big">{data.sessions}</strong>
            </div>
          </div>
          <div className="spend-days" role="img" aria-label={t("Cost per day")}>
            {data.per_day.map((d) => (
              <span
                key={d.day}
                className="spend-day"
                style={{ height: `${Math.max(2, (d.cost / peak) * 100)}%` }}
                title={`${d.day}: ${money(d.cost)} · ${count(d.tokens)} ${t("tokens")}`}
              />
            ))}
          </div>
          <div className="table-wrap">
            <table>
              <thead>
                <tr>
                  <th>{t("Site or folder")}</th>
                  <th className="num">{t("Sessions")}</th>
                  <th className="num">{t("Tokens")}</th>
                  <th className="num">{t("Cost")}</th>
                </tr>
              </thead>
              <tbody>
                {groups.map((g) => (
                  <GroupRows key={g.label} group={g} open={open === g.label} onToggle={() => setOpen(open === g.label ? null : g.label)} />
                ))}
              </tbody>
            </table>
          </div>
          {data.unpriced.length > 0 && (
            <p className="muted small">
              {t("No price known for {models}: their tokens are counted, their cost is not.", { models: data.unpriced.join(", ") })}
            </p>
          )}
          <p className="muted small">
            {t(
              "List API prices checked {date}. On a Claude or ChatGPT subscription nothing is paid per token; this is what the same work would cost through the API.",
              { date: data.prices_checked },
            )}
          </p>
        </>
      )}
    </section>
  );
}

function GroupRows({
  group,
  open,
  onToggle,
}: {
  group: { label: string; site: boolean; cost: number; tokens: number; sessions: number; rows: Spend["rows"] };
  open: boolean;
  onToggle: () => void;
}) {
  const t = useT();
  return (
    <>
      <tr>
        <td>
          <button type="button" className="btn ghost small spend-toggle" aria-expanded={open} onClick={onToggle}>
            {open ? "▾" : "▸"} <span className={group.site ? "" : "mono small"}>{group.label}</span>
          </button>
        </td>
        <td className="num">{group.sessions}</td>
        <td className="num">{count(group.tokens)}</td>
        <td className="num strong">{money(group.cost)}</td>
      </tr>
      {open &&
        group.rows.map((r) => (
          <tr key={`${r.folder}|${r.tool}|${r.model}`} className="muted small">
            <td>
              <span className="spend-sub">
                {toolName(r.tool)} · <span className="mono">{r.model}</span>
                {group.site && <span className="mono spend-folder">{r.folder}</span>}
              </span>
            </td>
            <td className="num">{r.sessions}</td>
            <td className="num" title={`${t("Input")} ${count(r.tokens.input)} · ${t("Output")} ${count(r.tokens.output)} · ${t("Cache write")} ${count(r.tokens.cache_write)} · ${t("Cache read")} ${count(r.tokens.cache_read)}`}>
              {count(total(r.tokens))}
            </td>
            <td className="num">{r.cost === null ? "—" : money(r.cost)}</td>
          </tr>
        ))}
    </>
  );
}
