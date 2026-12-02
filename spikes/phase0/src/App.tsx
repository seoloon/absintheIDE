import { getCurrentWebviewWindow } from "@tauri-apps/api/webviewWindow";
import { Workbench } from "./workbench/Workbench";
import { installDevHooks } from "./devhooks";

installDevHooks();

const windowLabel = getCurrentWebviewWindow().label;
// Lets the CDP test driver tell windows apart.
document.title = `Absinthe Spike — ${windowLabel}`;

export default function App() {
  return <Workbench windowLabel={windowLabel} />;
}
