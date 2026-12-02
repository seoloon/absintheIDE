import { TitleBar } from "@coresys/cscl-ui/tauri";
import { Workbench } from "./workbench/Workbench";
import { ThemeToggle } from "./workbench/ThemeToggle";

const windowLabel = new URLSearchParams(location.search).get("window") ?? "main";

export default function App() {
  return (
    <div className="flex h-full flex-col">
      <div className="flex items-stretch">
        <div data-tauri-drag-region className="m-3 mb-0 flex flex-1 items-center gap-2">
          <ThemeToggle />
        </div>
        <TitleBar />
      </div>
      <div className="min-h-0 flex-1 p-3">
        <Workbench windowLabel={windowLabel} />
      </div>
    </div>
  );
}
