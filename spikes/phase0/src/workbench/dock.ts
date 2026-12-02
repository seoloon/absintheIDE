import { createContext, useContext } from "react";
import type { DockviewApi } from "dockview-react";

export const DockContext = createContext<DockviewApi | null>(null);
export const useDock = () => useContext(DockContext);
export const absintheTheme = { name: "absinthe", className: "dockview-theme-absinthe", gap: 4 };
