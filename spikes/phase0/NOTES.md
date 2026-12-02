# Notes du prototype Phase 0

## Task 1 — squelette (Windows 11, 2026-12-02)
- dockview v8 : les composants React sont dans le paquet **`dockview-react`** (le paquet `dockview` ne réexporte que `dockview-core`). Licence MIT pour les deux.
- Thème dockview : aucune modification de cscl-ui nécessaire. Une classe `.dockview-theme-absinthe` (src/dockview-theme.css) mappe les variables `--dv-*` sur les tokens cscl-ui ; comme cscl-ui bascule ses tokens via `data-theme`, dockview suit sans code.
- `drag_drop_enabled: false` sur la fenêtre : le glisser d'onglet HTML5 de dockview fonctionne sous WebView2.
- Barre de titre : `TitleBar` de `@coresys/cscl-ui/tauri`. Côté Rust, l'état `TrafficLights` est indexé par label de fenêtre (cscl-ui v2.1.0 ne garde qu'un seul rect) → PR à proposer sur cscl-ui.
- Bundle JS > 500 kB (avertissement Vite) : à regarder pour le démarrage (lucide-react complet via cscl-ui ?).
- Non vérifié : compilation macOS (le contrôle croisé depuis Windows échoue sur `objc2-exception-helper`, qui demande le compilateur C d'Apple) → vérifié au point de passage Mac.
