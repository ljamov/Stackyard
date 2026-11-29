/** One line of a line-by-line compare. */
export type DiffLine = { kind: "same" | "add" | "remove"; text: string; a?: number; b?: number };

/**
 * The shortest list of added and removed lines that turns `a` into `b`
 * (Myers' method). Gives up past `limit` edits and reports every line as
 * changed, so a huge rewrite can't stall the window.
 */
export function diffLines(a: string[], b: string[], limit = 4000): DiffLine[] {
  // Same lines at both ends need no search.
  let start = 0;
  while (start < a.length && start < b.length && a[start] === b[start]) start++;
  let endA = a.length;
  let endB = b.length;
  while (endA > start && endB > start && a[endA - 1] === b[endB - 1]) {
    endA--;
    endB--;
  }
  const midA = a.slice(start, endA);
  const midB = b.slice(start, endB);
  const head: DiffLine[] = a.slice(0, start).map((text, i) => ({ kind: "same", text, a: i + 1, b: i + 1 }));
  const tail: DiffLine[] = a.slice(endA).map((text, i) => ({ kind: "same", text, a: endA + i + 1, b: endB + i + 1 }));
  return [...head, ...middle(midA, midB, start, limit), ...tail];
}

function middle(a: string[], b: string[], offset: number, limit: number): DiffLine[] {
  const n = a.length;
  const m = b.length;
  const max = n + m;
  const whole = (): DiffLine[] => [
    ...a.map((text, i): DiffLine => ({ kind: "remove", text, a: offset + i + 1 })),
    ...b.map((text, i): DiffLine => ({ kind: "add", text, b: offset + i + 1 })),
  ];
  if (n === 0 || m === 0) return whole();
  const v = new Int32Array(2 * max + 2);
  const trace: Int32Array[] = [];
  let found = false;
  for (let d = 0; d <= Math.min(max, limit); d++) {
    trace.push(v.slice());
    for (let k = -d; k <= d; k += 2) {
      let x = k === -d || (k !== d && v[max + k - 1] < v[max + k + 1]) ? v[max + k + 1] : v[max + k - 1] + 1;
      let y = x - k;
      while (x < n && y < m && a[x] === b[y]) {
        x++;
        y++;
      }
      v[max + k] = x;
      if (x >= n && y >= m) {
        found = true;
        break;
      }
    }
    if (found) break;
  }
  if (!found) return whole();
  // Walks back through the saved rounds to read the edits.
  const out: DiffLine[] = [];
  let x = n;
  let y = m;
  for (let d = trace.length - 1; d >= 0; d--) {
    const vd = trace[d];
    const k = x - y;
    const prevK = k === -d || (k !== d && vd[max + k - 1] < vd[max + k + 1]) ? k + 1 : k - 1;
    const prevX = d === 0 ? 0 : vd[max + prevK];
    const prevY = prevX - prevK;
    while (x > prevX && y > prevY) {
      x--;
      y--;
      out.push({ kind: "same", text: a[x], a: offset + x + 1, b: offset + y + 1 });
    }
    if (d === 0) break;
    if (x === prevX) {
      y--;
      out.push({ kind: "add", text: b[y], b: offset + y + 1 });
    } else {
      x--;
      out.push({ kind: "remove", text: a[x], a: offset + x + 1 });
    }
  }
  return out.reverse();
}

/** Splits text into lines, without the line endings. */
export function lines(text: string): string[] {
  if (text === "") return [];
  const out = text.split(/\r?\n/);
  if (out[out.length - 1] === "") out.pop();
  return out;
}
