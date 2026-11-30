// The browser preview's connection check and a small helper shared by
// the app and the preview.

import type { ConnectionReport, ProjectKind } from "./api";

export const inWordPress = (kind: ProjectKind) => kind === "wordpress-theme" || kind === "wordpress-plugin";

export function previewCheck(host: string): ConnectionReport {
  return {
    steps: [
      { stage: "find", status: "ok", detail: `${host} is at 203.0.113.10.` },
      { stage: "reach", status: "ok", detail: "Port 22 answered." },
      { stage: "handshake", status: "ok", detail: "Secure connection made; the server's key is SHA256:UpPwj7uui9zzOD1iFsVGgiYtIgjSBY1fpynswD4Z90A." },
      { stage: "login", status: "ok", detail: "Logged in as master." },
      {
        stage: "session",
        status: "failed",
        whose: "access",
        detail: `${host} accepted the login for master, then closed the connection; the server said: "Too many sessions".`,
        fix: "The login is right, but the account may not use it this way. In your hosting panel, check that SSH/SFTP access is turned on for master and the account is not suspended. Some hosts allow only one or two connections at once: close FileZilla or WinSCP, stop other clones from this server, wait a minute and try again.",
      },
      { stage: "files", status: "skipped", detail: "" },
      { stage: "commands", status: "skipped", detail: "" },
    ],
    key_changed: false,
  };
}
