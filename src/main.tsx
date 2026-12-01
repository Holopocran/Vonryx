import React from "react";
import ReactDOM from "react-dom/client";
import "./fonts.css";
import App from "./App";
import OverlayApp from "./OverlayApp";

const isOverlay = window.location.hash === "#overlay";
if (isOverlay) {
  document.documentElement.classList.add("is-overlay");
}

ReactDOM.createRoot(document.getElementById("root") as HTMLElement).render(
  <React.StrictMode>
    {isOverlay ? <OverlayApp /> : <App />}
  </React.StrictMode>,
);
