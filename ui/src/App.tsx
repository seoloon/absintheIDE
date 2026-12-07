import { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { getCurrentWebviewWindow } from "@tauri-apps/api/webviewWindow";
import { DialogsProvider } from "@coresys/cscl-ui";
import { core, type WindowInfo } from "./lib/core";
import { GlobalMenu } from "./lib/textMenu";
import { Home } from "./workbench/Home";
import { Workbench } from "./workbench/Workbench";
import { SshPrompts } from "./ssh/SshPrompts";
import { HelpDialog } from "./help/HelpDialog";
import { tr } from "./lib/i18n.ts";

const windowLabel = getCurrentWebviewWindow().label;
// Lets the CDP test driver tell windows apart.
document.title = `Absinthe — ${windowLabel}`;

export default function App() {
  const [info, setInfo] = useState<WindowInfo | null>(null);
  useEffect(() => void core.windowInfo(windowLabel).then(setInfo), []);
  // Measurement mode only (ABSINTHE_PERF=1): the core records the first painted frame once.
  useEffect(() => {
    if (info) requestAnimationFrame(() => requestAnimationFrame(() => void invoke("mark_interactive")));
  }, [info]);

  return (
    <DialogsProvider cancelLabel={tr("app.cancel")}>
      <GlobalMenu />
      <SshPrompts windowLabel={windowLabel} />
      <HelpDialog />
      {info === null ? null : info.workspace ? <Workbench info={info} workspace={info.workspace} /> : <Home windowLabel={windowLabel} />}
    </DialogsProvider>
  );
}
