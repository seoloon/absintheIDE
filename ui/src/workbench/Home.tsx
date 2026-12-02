import { useEffect, useState } from "react";
import { FolderOpen } from "lucide-react";
import { Button, ListRow, useDialogs } from "@coresys/cscl-ui";
import { TitleBar } from "@coresys/cscl-ui/tauri";
import { core, type RecentProject } from "../lib/core";
import { ThemeToggle } from "./ThemeToggle";
import { chooseAndOpenProject } from "./openProject";

/** Window without a project: open a folder or a recent project. */
export function Home({ windowLabel }: { windowLabel: string }) {
  const [recent, setRecent] = useState<RecentProject[]>([]);
  const dialogs = useDialogs();
  useEffect(() => void core.recentProjects().then(setRecent), []);

  return (
    <div className="flex h-full flex-col">
      <div className="flex items-stretch">
        <div data-tauri-drag-region className="m-3 mb-0 flex flex-1 items-center gap-1">
          <ThemeToggle />
        </div>
        <TitleBar />
      </div>
      <div className="mx-auto flex w-full max-w-lg flex-1 flex-col justify-center gap-6 p-6">
        <div>
          <h1 className="text-lg font-medium">Absinthe</h1>
          <p className="text-sm text-text-muted">Aucun projet ouvert.</p>
        </div>
        <Button variant="primary" onClick={() => void chooseAndOpenProject(windowLabel, false, dialogs)}>
          <FolderOpen size={16} /> Ouvrir un dossier…
        </Button>
        {recent.length > 0 && (
          <div className="flex flex-col gap-1">
            <h2 className="text-xs uppercase tracking-wide text-text-muted">Projets récents</h2>
            {recent.map((r) => (
              <ListRow key={r.path} selected={false} onClick={() => void chooseAndOpenProject(windowLabel, false, dialogs, r.path)}>
                <span className="flex min-w-0 flex-col">
                  <span className="text-sm">{r.name}</span>
                  <span className="truncate text-xs text-text-muted">{r.path}</span>
                </span>
              </ListRow>
            ))}
          </div>
        )}
      </div>
    </div>
  );
}
