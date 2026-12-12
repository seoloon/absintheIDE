# 0001 — Tauri plutôt que Slint pour l'interface

- **Remplacé par l'ADR 0012 (2026-12-12).**
- **Statut d'origine :** accepté (auteur, 2026-12-02) ; budgets Windows tenus, en attente des mesures macOS (ADR 0006).
- **Contexte :** le cahier des charges laissait le choix entre Slint et Tauri. Le design system imposé, cscl-ui, est en React + Tailwind v4 (avec une entrée `@coresys/cscl-ui/tauri`). L'IDE a besoin d'un éditeur de code, d'un terminal, de diffs et de rendu Markdown.
- **Options :**
  - **Slint** : plus léger, mais rien de prêt (éditeur, terminal, diff), cscl-ui à réécrire entièrement (0 % de réutilisation, double maintenance).
  - **Tauri** : réutilise cscl-ui et les briques web matures (CodeMirror, xterm.js). Coût : mémoire du moteur web, différences WebView2/WKWebView.
  - **Code-OSS/Theia** : Electron, workbench incompatible avec cscl-ui.
- **Décision :** Tauri 2.
- **Conséquences :** mesures Windows : démarrage 586 ms, 153 Mo avec un fichier de 100 000 lignes et un terminal, +31 Mo par fenêtre — loin des budgets. Tout ce qui est propre à macOS (WKWebView, barre de titre) reste à valider sur le Mac 8 Go.
