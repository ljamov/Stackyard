import { useEffect, useMemo, useRef, useState } from "react";
import { Icon } from "./Icon";

/** One file in a list of changes. */
export type TreeItem = {
  /** Relative, `/`-separated. */
  path: string;
  /** What happens to it: shown as a coloured label. */
  kind: "new" | "changed" | "delete" | "conflict" | "picked";
  /** The label for `kind`, e.g. "New" or "Delete on server". */
  label: string;
  /** Bytes copied; 0 for a delete. */
  bytes: number;
  /** A longer note shown on the label. */
  note?: string;
};

type Folder = { name: string; path: string; folders: Map<string, Folder>; files: TreeItem[]; all: TreeItem[] };

function size(bytes: number) {
  if (bytes < 1024) return `${bytes} B`;
  if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} KB`;
  if (bytes < 1024 ** 3) return `${(bytes / 1024 / 1024).toFixed(1)} MB`;
  return `${(bytes / 1024 ** 3).toFixed(2)} GB`;
}

function build(items: TreeItem[]): Folder {
  const root: Folder = { name: "", path: "", folders: new Map(), files: [], all: [] };
  for (const item of items) {
    const parts = item.path.split("/");
    let at = root;
    at.all.push(item);
    for (const part of parts.slice(0, -1)) {
      let next = at.folders.get(part);
      if (!next) {
        next = { name: part, path: at.path ? `${at.path}/${part}` : part, folders: new Map(), files: [], all: [] };
        at.folders.set(part, next);
      }
      next.all.push(item);
      at = next;
    }
    at.files.push(item);
  }
  return root;
}

/** A folder with nothing but one folder in it is shown joined with it, like `wp-content/themes/shop`. */
function joined(folder: Folder): { label: string; folder: Folder } {
  let label = folder.name;
  let at = folder;
  while (at.files.length === 0 && at.folders.size === 1) {
    const [only] = at.folders.values();
    label = `${label}/${only.name}`;
    at = only;
  }
  return { label, folder: at };
}

const KIND_ORDER: TreeItem["kind"][] = ["new", "changed", "conflict", "delete", "picked"];
const KIND_NAME: Record<TreeItem["kind"], string> = {
  new: "New",
  changed: "Changed",
  conflict: "Conflicts",
  delete: "Deletes",
  picked: "Picked",
};

/**
 * Changes as a folder tree with a box to tick for each file and folder,
 * a filter, and a count of what is picked. `onIgnore` adds an Ignore button
 * that puts a file or folder on the site's ignore list.
 */
export function ChangeTree({
  items,
  picked,
  onChange,
  onIgnore,
  onOpen,
  label,
}: {
  /** Shows what changed inside a file. */
  onOpen?: (path: string) => void;
  items: TreeItem[];
  picked: Set<string>;
  onChange: (picked: Set<string>) => void;
  onIgnore?: (path: string) => void;
  /** Names the tree for screen readers, e.g. "Files to upload". */
  label: string;
}) {
  const [filter, setFilter] = useState("");
  const [hidden, setHidden] = useState<Set<TreeItem["kind"]>>(new Set());
  const shown = useMemo(() => {
    const f = filter.trim().toLowerCase();
    return items.filter((i) => !hidden.has(i.kind) && (!f || i.path.toLowerCase().includes(f)));
  }, [items, filter, hidden]);
  const root = useMemo(() => build(shown), [shown]);
  // Small lists open whole; big ones show their top folders first.
  const [open, setOpen] = useState<Set<string>>(() => new Set());
  const [allOpen, setAllOpen] = useState(items.length <= 80);
  useEffect(() => {
    if (filter.trim()) setAllOpen(true);
  }, [filter]);
  const kinds = KIND_ORDER.filter((k) => items.some((i) => i.kind === k));
  const chosen = items.filter((i) => picked.has(i.path));
  const chosenBytes = chosen.reduce((n, i) => n + i.bytes, 0);

  function set(paths: TreeItem[], on: boolean) {
    const next = new Set(picked);
    for (const i of paths) {
      if (on) next.add(i.path);
      else next.delete(i.path);
    }
    onChange(next);
  }
  const isOpen = (path: string) => (allOpen ? !open.has(path) : open.has(path));
  function toggle(path: string) {
    const next = new Set(open);
    if (next.has(path)) next.delete(path);
    else next.add(path);
    setOpen(next);
  }

  return (
    <div className="stack tight change-tree">
      <div className="row wrap centered between">
        <div className="row wrap centered">
          <input
            type="search"
            className="change-filter"
            placeholder="Filter files"
            aria-label="Filter files"
            value={filter}
            onChange={(e) => setFilter(e.target.value)}
          />
          {kinds.length > 1 &&
            kinds.map((k) => (
              <button
                key={k}
                type="button"
                className={`ignore-chip toggle kind-${k}${hidden.has(k) ? " off" : ""}`}
                aria-pressed={!hidden.has(k)}
                onClick={() => {
                  const next = new Set(hidden);
                  if (next.has(k)) next.delete(k);
                  else next.add(k);
                  setHidden(next);
                }}
              >
                {KIND_NAME[k]} {items.filter((i) => i.kind === k).length}
              </button>
            ))}
        </div>
        <div className="row wrap centered">
          <button type="button" className="link small" onClick={() => set(shown, true)}>
            Tick all{shown.length < items.length ? " shown" : ""}
          </button>
          <button type="button" className="link small" onClick={() => set(shown, false)}>
            Untick all{shown.length < items.length ? " shown" : ""}
          </button>
          <button
            type="button"
            className="link small"
            onClick={() => {
              setAllOpen(!allOpen);
              setOpen(new Set());
            }}
          >
            {allOpen ? "Fold folders" : "Open folders"}
          </button>
        </div>
      </div>
      <div className="change-tree-body" role="tree" aria-label={label} aria-multiselectable="true">
        {shown.length === 0 && <p className="muted small">No file matches.</p>}
        <Rows folder={root} depth={0} picked={picked} set={set} isOpen={isOpen} toggle={toggle} onIgnore={onIgnore} onOpen={onOpen} />
      </div>
      <p className="small" role="status">
        {chosen.length} of {items.length} {items.length === 1 ? "file" : "files"} ticked
        {chosenBytes > 0 && ` (${size(chosenBytes)})`}.
      </p>
    </div>
  );
}

function Check({ items, picked, set, name }: { items: TreeItem[]; picked: Set<string>; set: (i: TreeItem[], on: boolean) => void; name: string }) {
  const ref = useRef<HTMLInputElement>(null);
  const count = items.filter((i) => picked.has(i.path)).length;
  const all = count === items.length && count > 0;
  useEffect(() => {
    if (ref.current) ref.current.indeterminate = count > 0 && !all;
  }, [count, all]);
  return <input ref={ref} type="checkbox" checked={all} aria-label={name} onChange={(e) => set(items, e.target.checked)} />;
}

function Rows({
  folder,
  depth,
  picked,
  set,
  isOpen,
  toggle,
  onIgnore,
  onOpen,
}: {
  onOpen?: (path: string) => void;
  folder: Folder;
  depth: number;
  picked: Set<string>;
  set: (i: TreeItem[], on: boolean) => void;
  isOpen: (path: string) => boolean;
  toggle: (path: string) => void;
  onIgnore?: (path: string) => void;
}) {
  const folders = [...folder.folders.values()].sort((a, b) => a.name.localeCompare(b.name));
  const files = [...folder.files].sort((a, b) => a.path.localeCompare(b.path));
  const pad = { paddingLeft: `${depth * 16 + 4}px` };
  return (
    <>
      {folders.map((f) => {
        const { label, folder: inner } = joined(f);
        const opened = isOpen(inner.path);
        const bytes = inner.all.reduce((n, i) => n + i.bytes, 0);
        return (
          <div key={f.path} role="none">
            <div className="tree-row folder" role="treeitem" aria-expanded={opened} aria-selected={false} style={pad}>
              <button type="button" className="tree-caret" aria-label={opened ? `Fold ${label}` : `Open ${label}`} onClick={() => toggle(inner.path)}>
                <span className={opened ? "caret open" : "caret"}>
                  <Icon name="chevron" />
                </span>
              </button>
              <Check items={inner.all} picked={picked} set={set} name={`All files in ${label}`} />
              <button type="button" className="tree-name mono" onClick={() => toggle(inner.path)}>
                {label}/
              </button>
              <span className="muted small tree-meta">
                {inner.all.length} {inner.all.length === 1 ? "file" : "files"}
                {bytes > 0 && ` · ${size(bytes)}`}
              </span>
              {onIgnore && (
                <button type="button" className="link small tree-ignore" title={`Never upload or download ${inner.path}/`} onClick={() => onIgnore(inner.path)}>
                  Ignore
                </button>
              )}
            </div>
            {opened && (
              <div role="group">
                <Rows folder={inner} depth={depth + 1} picked={picked} set={set} isOpen={isOpen} toggle={toggle} onIgnore={onIgnore} onOpen={onOpen} />
              </div>
            )}
          </div>
        );
      })}
      {files.map((i) => {
        const name = i.path.slice(i.path.lastIndexOf("/") + 1);
        return (
          <div key={i.path} className="tree-row" role="treeitem" aria-selected={picked.has(i.path)} style={pad}>
            <span className="tree-caret" />
            <input type="checkbox" checked={picked.has(i.path)} aria-label={i.path} onChange={(e) => set([i], e.target.checked)} />
            {onOpen && i.kind === "changed" ? (
              <button type="button" className="tree-name tree-open mono" title={`See what changed in ${i.path}`} onClick={() => onOpen(i.path)}>
                {name}
              </button>
            ) : (
              <span className="tree-name mono" title={i.path}>
                {name}
              </span>
            )}
            <span className={`tree-kind kind-${i.kind}`} title={i.note}>
              {i.label}
            </span>
            <span className="muted small tree-meta">{i.bytes > 0 ? size(i.bytes) : ""}</span>
            {onIgnore && (
              <button type="button" className="link small tree-ignore" title={`Never upload or download ${i.path}`} onClick={() => onIgnore(i.path)}>
                Ignore
              </button>
            )}
          </div>
        );
      })}
    </>
  );
}

const REMEMBER_PREFIX = "stackyard.unticked.";
const REMEMBER_MAX = 2000;

/** Files the user unticked last time for this list (a server or a live site), so they start unticked. */
export function rememberedUnticked(key: string): Set<string> {
  try {
    const raw = localStorage.getItem(REMEMBER_PREFIX + key);
    const list: unknown = raw ? JSON.parse(raw) : [];
    return new Set(Array.isArray(list) ? list.filter((x): x is string => typeof x === "string") : []);
  } catch {
    return new Set();
  }
}

/** Remembers what is unticked in `paths` now; files not in this list stay remembered for when they change again. */
export function rememberUnticked(key: string, paths: string[], picked: Set<string>) {
  try {
    const shown = new Set(paths);
    const kept = [...rememberedUnticked(key)].filter((p) => !shown.has(p));
    const now = paths.filter((p) => !picked.has(p));
    const all = [...now, ...kept].slice(0, REMEMBER_MAX);
    if (all.length) localStorage.setItem(REMEMBER_PREFIX + key, JSON.stringify(all));
    else localStorage.removeItem(REMEMBER_PREFIX + key);
  } catch {
    // Remembering is only a convenience.
  }
}

/** Ticked to start with: every path, less what was unticked last time (and `also`). */
export function startTicked(key: string, paths: string[], also: (p: string) => boolean = () => false) {
  const off = rememberedUnticked(key);
  return new Set(paths.filter((p) => !off.has(p) && !also(p)));
}
