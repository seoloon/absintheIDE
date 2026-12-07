import React from "react";
import ReactDOM from "react-dom/client";
import "@fontsource/sora/400.css";
import "@fontsource/sora/500.css";
import "@fontsource/sora/600.css";
import "@fontsource/jetbrains-mono/400.css";
import "@fontsource/jetbrains-mono/500.css";
import "./theme.css";
import { installSettings } from "./lib/settings";
import { installKeybindings } from "./workbench/shortcuts";
import App from "./App";
import { installErrorReporting } from "./lib/reportError";

installErrorReporting();

void installSettings();
void installKeybindings();

ReactDOM.createRoot(document.getElementById("root") as HTMLElement).render(
  <React.StrictMode>
    <App />
  </React.StrictMode>,
);
