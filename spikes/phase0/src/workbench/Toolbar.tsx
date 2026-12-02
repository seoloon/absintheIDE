import { open } from "@tauri-apps/plugin-dialog";
import { FileCode } from "lucide-react";
import { IconButton } from "@coresys/cscl-ui";
import { TitleBar } from "@coresys/cscl-ui/tauri";
import { useDock } from "./dock";
import { ThemeToggle } from "./ThemeToggle";

let seq = 0;

export function Toolbar() {
  const dock = useDock();
  const openFile = async () => {
    const path = await open({ multiple: false, directory: false });
    if (!path || !dock) return;
    dock.addPanel({ id: `editor-${++seq}`, component: "editor", title: path.split(/[\/]/).pop()!, params: { path } });
  };
  return (
    <div className="flex items-stretch">
      <div data-tauri-drag-region className="m-3 mb-0 flex flex-1 items-center gap-1">
        <ThemeToggle />
        <IconButton aria-label="Ouvrir un fichier" onClick={openFile} disabled={!dock}>
          <FileCode size={16} />
        </IconButton>
      </div>
      <TitleBar />
    </div>
  );
}
