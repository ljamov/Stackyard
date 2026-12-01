import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import "@fontsource-variable/onest";
import "@fontsource/geist-mono/400.css";
import "@fontsource/geist-mono/700.css";
import "@fontsource/outfit/600.css";
import "@fontsource/outfit/700.css";
import "./styles.css";
import { App } from "./App";
import { startAppearance } from "./lib/appearance";
import { startViewOptions } from "./lib/viewOptions";
import { I18nProvider, loadLanguage, savedLanguage } from "./lib/i18n";
import { catchPageErrors } from "./lib/applog";
import { Crashed } from "./components/Crashed";
import { TerminalWindow } from "./components/TerminalWindow";

// A window of terminals popped out of the main window opens this page with ?terminals=<its label>.
const terminalWindow = new URLSearchParams(location.search).get("terminals");

catchPageErrors();
startAppearance();
startViewOptions();

// The language's words load before the first paint, so English never flashes.
loadLanguage(savedLanguage()).then((initial) =>
  createRoot(document.getElementById("root")!).render(
    <StrictMode>
      <I18nProvider initial={initial}>
        <Crashed where="the window" full>
          {terminalWindow ? <TerminalWindow label={terminalWindow} /> : <App />}
        </Crashed>
      </I18nProvider>
    </StrictMode>,
  ),
);
