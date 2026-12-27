# 0012 — GPUI pour l'interface, à la place de Tauri

- **Statut :** accepté (auteur, 2026-12-12). Remplace les ADR 0001 (Tauri), 0003 (CodeMirror), 0004 (dockview) et, pour
  l'affichage, 0005 (xterm.js). L'ADR 0002 reste : l'état appartient au cœur Rust, l'interface l'affiche.
- **Contexte :** l'interface web (React, CodeMirror, dockview, xterm.js dans WebView2 / WKWebView) coûtait la mémoire d'un
  navigateur, se comportait différemment sous Windows et macOS, et faisait passer chaque frappe par un pont JSON.
- **Options :**
  - **Garder Tauri** et alléger l'interface : le moteur web reste, avec ses différences entre systèmes.
  - **GPUI** (le moteur de Zed) : tout en Rust, dessiné par la carte graphique. Coût : l'interface entière à réécrire, une
    bibliothèque jeune dont l'API bouge.
- **Décision :** GPUI, avec `gpui-component` (dock, éditeur, champs) et `alacritty_terminal` (émulation du terminal).
  L'interface a été reproduite écran par écran ; les crates du cœur n'ont presque pas changé.
- **Mesures (Windows, build release) :** frappe p95 **1,65 ms** dans un fichier de 100 000 lignes (budget : 16 ms ; 11,5 ms
  avec l'ancienne interface). Mémoire privée : 141 Mo au repos, 174 Mo avec ce fichier et un terminal, contre 251 Mo
  avant dans le même scénario. macOS reste à mesurer.

## Conséquences

- **`gpui-component` est copié dans le dépôt** (`third_party/gpui-component`, Apache-2.0) avec nos correctifs : habillage des
  onglets, gouttière, barres de défilement, demande avant de fermer un onglet. Le mettre à jour, c'est reprendre ces
  correctifs (`git log -- third_party`). `gpui-kit` vient de crates.io, version épinglée.
  `gpui-pre` (GPUI) est copié pour un seul correctif (`svg_renderer.rs`) : un SVG n'ouvre aucun fichier lié, un chemin
  réseau y enverrait les identifiants Windows.
  `gpui-base` est copié aussi (`third_party/gpui-base`) pour un seul correctif : 4 px entre deux panneaux d'un même découpage
  (`resizable/panel.rs`).
- **Panneaux de plugins :** plus de page web. Un panneau est une vue décrite en JSON, dessinée par l'IDE (ADR 0010, API
  inchangée pour le reste).
- **Le CLI de Tauri reste comme empaqueteur** (`crates/app/tauri.conf.json`) : installateur NSIS, `.app`, `.dmg` et signatures
  des mises à jour. L'application n'utilise pas Tauri. Même identifiant, même canal et même clé qu'avant : une installation
  existante passe à la nouvelle application par la mise à jour habituelle.
- **Abandonné ou en attente :** voir `docs/a-faire.md`. GPUI n'a ni flou d'arrière-plan, ni transition au survol, et le
  zoom de l'interface n'existe que sous Windows.
