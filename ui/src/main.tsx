import React, { useEffect } from "react";
import ReactDOM from "react-dom/client";
import "@fontsource/sora/400.css";
import "@fontsource/sora/500.css";
import "@fontsource/sora/600.css";
import "@fontsource/jetbrains-mono/400.css";
import "@fontsource/jetbrains-mono/500.css";
import "./theme.css";
import { useContextMenu } from "@coresys/cscl-ui";
import { installSettings } from "./lib/settings";
import { installContextMenu } from "./lib/textMenu";
import App from "./App";

void installSettings();

/** The window-wide right-click: never the browser's menu; the text fields' menu. */
function GlobalMenu() {
  const menu = useContextMenu();
  const { open } = menu;
  useEffect(() => installContextMenu(open), []); // `open` only sets this component's state
  return menu.element;
}

ReactDOM.createRoot(document.getElementById("root") as HTMLElement).render(
  <React.StrictMode>
    <App />
    <GlobalMenu />
  </React.StrictMode>,
);
