import { useState } from "react";
import { Moon, Sun } from "lucide-react";
import { IconButton } from "@coresys/cscl-ui";

export function ThemeToggle() {
  const [light, setLight] = useState(document.documentElement.dataset.theme === "light");
  const toggle = () => {
    const next = !light;
    if (next) document.documentElement.dataset.theme = "light";
    else delete document.documentElement.dataset.theme;
    setLight(next);
  };
  return (
    <IconButton aria-label={light ? "Thème sombre" : "Thème clair"} onClick={toggle}>
      {light ? <Moon size={16} /> : <Sun size={16} />}
    </IconButton>
  );
}
