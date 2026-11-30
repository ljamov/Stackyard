// Which AI coding agent a terminal is running, and whether it is working or
// waiting for an answer. A terminal knows an agent from the command typed
// (`claude`, `codex`, …) or from the banner the agent prints when it starts;
// it is working while it prints and waiting once it has been quiet a moment.

export type AgentState = "working" | "waiting";

export type AgentRun = {
  /** The logo id (see brands.ts), e.g. `claude`. */
  tool: string;
  name: string;
  state: AgentState;
  /** Milliseconds since 1970 it started. */
  since: number;
  /** It stopped to wait while nobody was looking at its terminal. */
  attention: boolean;
};

type AgentTool = { tool: string; name: string; commands: string[]; banner: RegExp };

export const AGENT_TOOLS: AgentTool[] = [
  { tool: "claude", name: "Claude Code", commands: ["claude"], banner: /Claude Code/ },
  { tool: "codex", name: "Codex", commands: ["codex"], banner: /OpenAI Codex/ },
  { tool: "gemini", name: "Gemini CLI", commands: ["gemini"], banner: /Gemini CLI/ },
  { tool: "copilot", name: "GitHub Copilot", commands: ["copilot"], banner: /GitHub Copilot CLI/ },
  { tool: "qwen", name: "Qwen Code", commands: ["qwen"], banner: /Qwen Code/ },
  { tool: "opencode", name: "OpenCode", commands: ["opencode"], banner: /\bopencode\b.*\bv?\d+\.\d+/i },
  { tool: "aider", name: "Aider", commands: ["aider"], banner: /^Aider v\d/m },
  { tool: "cursor", name: "Cursor Agent", commands: ["cursor-agent"], banner: /Cursor Agent/ },
];

/** How long an agent prints nothing before it counts as waiting. */
export const QUIET_MS = 2500;

/** The agent a typed command line starts, if any: `claude`, `claude.cmd -c`, `npx codex`. */
export function agentForCommand(line: string): AgentTool | null {
  const words = line.trim().split(/\s+/);
  const first = (words[0] === "npx" || words[0] === "bunx" ? words[1] : words[0]) ?? "";
  const name = first
    .toLowerCase()
    .replace(/^.*[\\/]/, "")
    .replace(/\.(cmd|exe|ps1|bat)$/, "");
  return AGENT_TOOLS.find((a) => a.commands.includes(name)) ?? null;
}

const ANSI = /\x1b\[[0-9;?]*[ -/]*[@-~]|\x1b\][^\x07\x1b]*(?:\x07|\x1b\\)|\x1b[@-Z\\-_]/g;

/** The agent whose start-up banner is in what a terminal printed, if any. */
export function agentForOutput(data: string): AgentTool | null {
  if (data.length > 20_000) return null;
  const text = data.replace(ANSI, "");
  return AGENT_TOOLS.find((a) => a.banner.test(text)) ?? null;
}

/**
 * Follows what is typed into a shell, a line at a time, well enough to see
 * a command's name: backspace takes a letter off, Enter ends the line, and
 * keys like the arrows (history, moving inside the line) make it unknown.
 */
export class TypedLine {
  private line = "";
  private known = true;

  /** Returns the finished line when `data` ends one with Enter. */
  feed(data: string): string | null {
    let done: string | null = null;
    for (let i = 0; i < data.length; i++) {
      const c = data[i];
      if (c === "\r" || c === "\n") {
        done = this.known ? this.line : null;
        this.line = "";
        this.known = true;
      } else if (c === "\x7f" || c === "\b") {
        this.line = this.line.slice(0, -1);
      } else if (c === "\x1b") {
        // An arrow or other key: the line may now be anything.
        this.known = false;
        while (i + 1 < data.length && !/[A-Za-z~]/.test(data[i + 1])) i++;
        i++;
      } else if (c === "\x03" || c === "\x15") {
        this.line = "";
        this.known = true;
      } else if (c >= " ") {
        this.line += c;
      }
    }
    return done;
  }
}
