import React from "react";
import ReactDOM from "react-dom/client";
import "./fonts.css";
import { api, normalizeTheme } from "./api";
import App from "./App";
import OverlayApp from "./OverlayApp";

const bootTheme = normalizeTheme(localStorage.getItem("vonryx-theme"));
document.documentElement.dataset.theme = bootTheme;

const isOverlay = window.location.hash === "#overlay";
if (isOverlay) {
  document.documentElement.classList.add("is-overlay");
}

// Registra erros não tratados da interface no vonryx.log local
window.addEventListener("error", (ev) => {
  const msg = `${ev.message || "erro"} @ ${ev.filename || "?"}:${ev.lineno || 0}:${ev.colno || 0}`;
  api.logFrontendError(isOverlay ? "overlay.onerror" : "main.onerror", msg);
});
window.addEventListener("unhandledrejection", (ev) => {
  const reason = ev.reason instanceof Error ? `${ev.reason.message} | ${ev.reason.stack || ""}` : String(ev.reason);
  api.logFrontendError(isOverlay ? "overlay.rejection" : "main.rejection", reason);
});

class ErrorBoundary extends React.Component<
  { children: React.ReactNode },
  { error: Error | null; copied: boolean }
> {
  constructor(props: { children: React.ReactNode }) {
    super(props);
    this.state = { error: null, copied: false };
  }

  static getDerivedStateFromError(error: Error) {
    return { error, copied: false };
  }

  componentDidCatch(error: Error, info: React.ErrorInfo) {
    api.logFrontendError(
      "ErrorBoundary",
      `${error.message} | ${info.componentStack || error.stack || ""}`,
    );
  }

  render() {
    if (!this.state.error) return this.props.children;
    if (isOverlay) return null;
    return (
      <div
        style={{
          minHeight: "100vh",
          display: "flex",
          flexDirection: "column",
          alignItems: "center",
          justifyContent: "center",
          gap: 16,
          padding: 32,
          background: "#141415",
          color: "#ededed",
          fontFamily: "Inter, Segoe UI, sans-serif",
          textAlign: "center",
        }}
      >
        <div style={{ fontSize: 12, color: "#a855f7", fontWeight: 500 }}>
          Relatório de erro · VONRYX
        </div>
        <h1 style={{ fontSize: 24, fontWeight: 600, letterSpacing: "-0.02em", margin: 0 }}>
          A interface encontrou um erro inesperado
        </h1>
        <p style={{ maxWidth: 520, color: "#a1a1a6", fontSize: 14, lineHeight: 1.5, margin: 0 }}>
          O erro foi gravado em <code>%LOCALAPPDATA%\VONRYX\logs\vonryx.log</code>. Você pode copiar os logs abaixo
          para enviar ao suporte ou recarregar o aplicativo.
        </p>
        <pre
          style={{
            maxWidth: 620,
            width: "100%",
            textAlign: "left",
            background: "#19191b",
            border: "1px solid rgba(237, 237, 237, 0.08)",
            borderRadius: 12,
            padding: 16,
            fontSize: 12,
            fontFamily: "JetBrains Mono, Consolas, monospace",
            color: "#ededed",
            overflow: "auto",
            maxHeight: 160,
          }}
        >
          {this.state.error.message}
        </pre>
        <div style={{ display: "flex", gap: 8, flexWrap: "wrap", justifyContent: "center" }}>
          <button
            onClick={async () => {
              const logs = await api.getRecentLogs(120).catch(() => this.state.error?.stack || "");
              await navigator.clipboard?.writeText(logs).catch(() => {});
              this.setState({ copied: true });
            }}
            style={{
              height: 36,
              padding: "0 16px",
              borderRadius: 8,
              border: "1px solid rgba(237, 237, 237, 0.14)",
              background: "#232325",
              color: "#ededed",
              cursor: "pointer",
              fontWeight: 500,
              fontSize: 13,
            }}
          >
            {this.state.copied ? "Logs copiados" : "Copiar últimos logs"}
          </button>
          <button
            onClick={() => api.openLogsFolder()}
            style={{
              height: 36,
              padding: "0 16px",
              borderRadius: 8,
              border: "1px solid rgba(237, 237, 237, 0.08)",
              background: "#19191b",
              color: "#a1a1a6",
              cursor: "pointer",
              fontWeight: 500,
              fontSize: 13,
            }}
          >
            Abrir pasta de logs
          </button>
          <button
            onClick={() => window.location.reload()}
            style={{
              height: 36,
              padding: "0 16px",
              borderRadius: 8,
              border: 0,
              background: "#9333ea",
              color: "#ffffff",
              cursor: "pointer",
              fontWeight: 500,
              fontSize: 13,
            }}
          >
            Recarregar VONRYX
          </button>
        </div>
      </div>
    );
  }
}

ReactDOM.createRoot(document.getElementById("root") as HTMLElement).render(
  <React.StrictMode>
    <ErrorBoundary>{isOverlay ? <OverlayApp /> : <App />}</ErrorBoundary>
  </React.StrictMode>,
);
