# Notes du prototype Phase 0

## Task 1 — squelette (Windows 11, 2026-12-02)
- dockview v8 : les composants React sont dans le paquet **`dockview-react`** (le paquet `dockview` ne réexporte que `dockview-core`). Licence MIT pour les deux.
- Thème dockview : aucune modification de cscl-ui nécessaire. Une classe `.dockview-theme-absinthe` (src/dockview-theme.css) mappe les variables `--dv-*` sur les tokens cscl-ui ; comme cscl-ui bascule ses tokens via `data-theme`, dockview suit sans code.
- `drag_drop_enabled: false` sur la fenêtre : le glisser d'onglet HTML5 de dockview fonctionne sous WebView2.
- Barre de titre : `TitleBar` de `@coresys/cscl-ui/tauri`. Côté Rust, l'état `TrafficLights` est indexé par label de fenêtre (cscl-ui v2.1.0 ne garde qu'un seul rect) → PR à proposer sur cscl-ui.
- Bundle JS > 500 kB (avertissement Vite) : à regarder pour le démarrage (lucide-react complet via cscl-ui ?).
- Non vérifié : compilation macOS (le contrôle croisé depuis Windows échoue sur `objc2-exception-helper`, qui demande le compilateur C d'Apple) → vérifié au point de passage Mac.

## Task 2 — éditeur
- CodeMirror 6 : thème entièrement en variables CSS cscl-ui (suit `data-theme` sans JS) ; coloration via `HighlightStyle` sur les couleurs `--color-swatch-*`.
- Fichier de 100 000 lignes (2,1 Mo) : ouverture et affichage immédiats à l'œil (mesure chiffrée en Task 8).
- Aide de mesure : `SPIKE_OPEN="chemin1;chemin2"` ouvre ces fichiers au démarrage (évite de piloter le dialogue natif).

## Task 5 — terminal et « Envoyer vers la fenêtre… » (Windows)
- Pilotage des tests sans souris ni focus système : WebView2 lancé avec `WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS=--remote-debugging-port=9222`, puis CDP (évaluation JS, clics, frappes, captures de la page). Aides de test `window.__spike` en mode dev uniquement (`src/devhooks.ts`).
- Vérifié : `ping -t` lancé dans un terminal, envoyé dans une nouvelle fenêtre → historique réaffiché, sortie en direct continue. Fermeture de cette fenêtre → le panneau revient dans `main`, le ping tourne toujours (Review Focus 2). Déplacer le dernier panneau d'une fenêtre → la fenêtre se ferme (Review Focus 5). Déplacement interne à dockview (split) → le cœur garde le panneau, rien n'est tué.
- Sortie terminal en octets bruts (`InvokeResponseBody::Raw` → `ArrayBuffer`).
- Piège : un bouton resté focalisé reçoit les espaces tapés (a créé des terminaux en trop pendant le test) — en Phase 1, rendre le focus à l'éditeur/terminal après une action de barre d'outils.
- Non vérifié ici : deux écrans physiques (la machine de dev en a-t-elle un second ? à faire en Task 8).

## Task 6 — glisser-déposer entre fenêtres (approche A, stratégie HTML5)
- Implémenté : la source marque le glisser (`application/x-absinthe-panel`) et prévient le cœur (`begin_panel_drag`) ; la cible accepte le glisser « externe » (`onUnhandledDragOver` → `accept()`), dockview affiche **son propre aperçu de dépôt**, et `onDidDrop` → `drop_panel_here` (groupe + position). Lâcher hors de toute fenêtre → `end_panel_drag_outside` crée une fenêtre sous le curseur.
- **Vérifié au niveau navigateur (CDP, `scripts/test/dnd.mjs`)** : glisser intercepté dans la source (le seul type transporté est bien `application/x-absinthe-panel`), rejoué dans la cible → aperçu affiché, dépôt au centre (onglet ajouté) et sur un bord (division créée), panneau retiré de la source.
- **Non vérifié : le vrai glisser OS entre deux fenêtres WebView2** (OLE transporte-t-il le type MIME personnalisé d'un webview à l'autre ?), le lâcher sur le bureau, et Échap. → vérification manuelle par l'auteur (souris réelle).
