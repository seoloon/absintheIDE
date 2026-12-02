import { getCurrentWebviewWindow } from "@tauri-apps/api/webviewWindow";
import { TitleBar } from "@coresys/cscl-ui/tauri";
import { ThemeToggle } from "./workbench/ThemeToggle";

const windowLabel = getCurrentWebviewWindow().label;
// Lets the CDP test driver tell windows apart.
document.title = `Absinthe — ${windowLabel}`;

export default function App() {
  return (
    <div className="flex h-full flex-col">
      <div className="flex items-stretch">
        <div data-tauri-drag-region className="m-3 mb-0 flex flex-1 items-center gap-1">
          <ThemeToggle />
        </div>
        <TitleBar />
      </div>
      <div className="flex flex-1 items-center justify-center text-sm text-text-muted">Aucun projet ouvert</div>
    </div>
  );
}
