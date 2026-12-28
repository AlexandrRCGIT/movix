import React from "react";
import ReactDOM from "react-dom/client";
import { isTauri } from "@tauri-apps/api/core";
import { getCurrentWindow } from "@tauri-apps/api/window";
import App from "./App";
import "./index.css";

function Startup() {
  React.useEffect(() => {
    if (!isTauri()) return;
    const main = getCurrentWindow();
    let shown = false;
    const reveal = () => {
      if (shown) return;
      shown = true;
      void main.show().then(() => main.setFocus()).catch(console.error);
    };
    // Let WebView2 paint the committed UI before exposing the transparent host.
    let frame = requestAnimationFrame(() => {
      frame = requestAnimationFrame(reveal);
    });
    // Hidden webviews can suspend animation frames.
    const timer = window.setTimeout(reveal, 250);
    return () => {
      cancelAnimationFrame(frame);
      clearTimeout(timer);
    };
  }, []);
  return <App />;
}

ReactDOM.createRoot(document.getElementById("root") as HTMLElement).render(
  <React.StrictMode>
    <Startup />
  </React.StrictMode>,
);
