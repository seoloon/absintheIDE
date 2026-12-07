import { useEffect, useState } from "react";
import { Layers } from "lucide-react";
import { DropdownMenu } from "@coresys/cscl-ui";
import { Tooltip } from "../lib/Tooltip";
import { onCore } from "../lib/core";
import { useFail } from "../lib/clipboard";
import { useWorkbench } from "./context";
import { db } from "../db/dbStore";
import type { EnvList } from "../db/dbModel";
import { tr } from "../lib/i18n.ts";

/** The status bar's environment (« dev », « test »…): the variables new terminals and tasks of the project start with.
 * Terminals already open keep theirs (the core says so). */
export function EnvironmentPicker() {
  const { windowLabel } = useWorkbench();
  const fail = useFail();
  const [list, setList] = useState<EnvList | null>(null);
  useEffect(() => {
    const load = () => void db.envList(windowLabel).then(setList, () => setList(null));
    load();
    const off = onCore(windowLabel, (e) => { if (e.type === "environmentChanged") load(); });
    return () => void off.then((f) => f());
  }, [windowLabel]);
  if (!list || list.environments.length < 2) return null;
  return (
    <DropdownMenu
      items={list.environments.map((e) => ({ type: "item" as const, key: e.name, label: `${e.name}${e.name === list.active ? " ✓" : ""}`, onSelect: () => void db.envSwitch(windowLabel, e.name).catch(fail) }))}
      trigger={(open) => (
        <Tooltip label={tr("environmentPicker.project_environment_variables_of_new")}>
          <button type="button" onClick={open} className="flex h-6 items-center gap-1.5 whitespace-nowrap rounded-[6px] px-2 text-[11.5px] text-text-muted hover:bg-surface-hover hover:text-text"><Layers size={13} strokeWidth={1.75} />{list.active}</button>
        </Tooltip>
      )}
    />
  );
}
