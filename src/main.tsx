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
          gap: 14,
          padding: 32,
          background: "#07050c",
          color: "#f2effa",
          fontFamily: "Inter, Segoe UI, sans-serif",
          textAlign: "center",
        }}
      >
        <div style={{ fontSize: 11, letterSpacing: "0.2em", color: "#ff7a18", fontWeight: 700 }}>
          VONRYX · RELATÓRIO DE ERRO
        </div>
        <h1 style={{ fontSize: 24, margin: 0 }}>A interface encontrou um erro inesperado</h1>
        <p style={{ maxWidth: 520, color: "#9a91b3", fontSize: 13.5, margin: 0 }}>
          O erro já foi gravado automaticamente em <code>%LOCALAPPDATA%\VONRYX\logs\vonryx.log</code>. Você pode
          copiar os logs abaixo para enviar ao suporte ou recarregar o aplicativo.
        </p>
        <pre
          style={{
            maxWidth: 620,
            width: "100%",
            textAlign: "left",
            background: "#141022",
            border: "1px solid #2a2142",
            borderRadius: 10,
            padding: 12,
            fontSize: 11.5,
            color: "#e9d5ff",
            overflow: "auto",
            maxHeight: 160,
          }}
        >
          {this.state.error.message}
        </pre>
        <div style={{ display: "flex", gap: 10, flexWrap: "wrap", justifyContent: "center" }}>
          <button
            onClick={async () => {
              const logs = await api.getRecentLogs(120).catch(() => this.state.error?.stack || "");
              await navigator.clipboard?.writeText(logs).catch(() => {});
              this.setState({ copied: true });
            }}
            style={{
              padding: "9px 14px",
              borderRadius: 8,
              border: "1px solid #a855f7",
              background: "rgba(168,85,247,0.2)",
              color: "#fff",
              cursor: "pointer",
              fontWeight: 600,
            }}
          >
            {this.state.copied ? "✓ Logs copiados!" : "Copiar últimos logs"}
          </button>
          <button
            onClick={() => api.openLogsFolder()}
            style={{
              padding: "9px 14px",
              borderRadius: 8,
              border: "1px solid #44366b",
              background: "#141022",
              color: "#f2effa",
              cursor: "pointer",
              fontWeight: 600,
            }}
          >
            Abrir pasta de logs
          </button>
          <button
            onClick={() => window.location.reload()}
            style={{
              padding: "9px 14px",
              borderRadius: 8,
              border: 0,
              background: "linear-gradient(135deg,#a855f7,#ff7a18)",
              color: "#fff",
              cursor: "pointer",
              fontWeight: 700,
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
