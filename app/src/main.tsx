import React from "react";
import ReactDOM from "react-dom/client";
import "@fontsource-variable/cinzel";
import "@fontsource/alegreya-sans/400.css";
import "@fontsource/alegreya-sans/500.css";
import "@fontsource/alegreya-sans/700.css";
import "@fontsource/alegreya-sans/800.css";
import { getCurrentWindow } from "@tauri-apps/api/window";
import App from "./App";
import Overlay from "./Overlay";

// The same page serves the main window and the item oracle overlay.
const isOverlay = (() => {
  try {
    return getCurrentWindow().label === "oracle";
  } catch {
    return new URLSearchParams(location.search).has("overlay");
  }
})();

ReactDOM.createRoot(document.getElementById("root") as HTMLElement).render(
  <React.StrictMode>{isOverlay ? <Overlay /> : <App />}</React.StrictMode>,
);
