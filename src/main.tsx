import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import App from "./App";
import { ErrorBoundary } from "./components/ErrorBoundary";
import { TooltipProvider } from "./components/ui/tooltip";
import { Toaster } from "./components/ui/sonner";
import "./index.css";

// #region debug-point A:main-tsx-entry
const _dbgMain = (m: string, d?: Record<string, unknown>) => {
  try {
    void fetch("http://127.0.0.1:7777/event", {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ sessionId: "tauri-transparent-stall", runId: "pre", hypothesisId: "A", location: "main.tsx", msg: `[DEBUG] ${m}`, data: d ?? {}, ts: Date.now() })
    }).catch(() => {});
  } catch { /* noop */ }
};
_dbgMain("main.tsx module executed", { htmlStart: (window as unknown as { __dbgHtmlStart?: number }).__dbgHtmlStart });
// #endregion

const root = document.getElementById("root");

if (!root) {
  throw new Error("React root element was not found.");
}

createRoot(root).render(
  <StrictMode>
    <ErrorBoundary>
      <TooltipProvider delayDuration={200}>
        <App />
        <Toaster />
      </TooltipProvider>
    </ErrorBoundary>
  </StrictMode>
);

// #region debug-point A:react-root-rendered
_dbgMain("React root.render() called");
// #endregion
