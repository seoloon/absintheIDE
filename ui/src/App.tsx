import { useEffect, useState } from "react";
import { getCurrentWebviewWindow } from "@tauri-apps/api/webviewWindow";
import { DialogsProvider } from "@coresys/cscl-ui";
import { core, type WindowInfo } from "./lib/core";
import { Home } from "./workbench/Home";
import { Workbench } from "./workbench/Workbench";

const windowLabel = getCurrentWebviewWindow().label;
// Lets the CDP test driver tell windows apart.
document.title = `Absinthe — ${windowLabel}`;

export default function App() {
  const [info, setInfo] = useState<WindowInfo | null>(null);
  useEffect(() => void core.windowInfo(windowLabel).then(setInfo), []);

  return (
    <DialogsProvider cancelLabel="Annuler">
      {info === null ? null : info.workspace ? <Workbench info={info} workspace={info.workspace} /> : <Home windowLabel={windowLabel} />}
    </DialogsProvider>
  );
}
