# Phase 2 — Intelligence (LSP, Rust, TypeScript, Slint, débogage) : plan d'implémentation

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.
>
> **Statut : provisoire, sans séance de conception.** Avant exécution : courte conception validée par l'auteur (`docs/superpowers/specs/`), puis détail des étapes de chaque tâche. Les décisions marquées *(choix de l'assistant)* sont à confirmer.

**Goal:** Diagnostics, autocomplétion, navigation, renommage, actions de code et formatage via les language servers officiels pour Rust, TypeScript/Next.js, Slint, HTML/CSS/Tailwind, ESLint ; intégration Cargo ; débogage Rust et Node via DAP.

**Architecture:** *(choix de l'assistant)* Le cœur Rust est **le seul client** de chaque language server (un serveur par projet et par langage, démarré à l'ouverture du premier fichier concerné). Il agit comme **multiplexeur LSP** : chaque fenêtre utilise `@codemirror/lsp-client` (interface prête à l'emploi : complétion, survol, diagnostics, renommage…) avec un transport Tauri vers le cœur. Le cœur réécrit les identifiants de requête, ignore les `didOpen`/`didChange`/`didClose` des fenêtres (c'est lui qui les envoie, puisqu'il détient les documents) et diffuse les notifications du serveur (diagnostics) à toutes les fenêtres.
*Alternative écartée :* un client LSP par fenêtre. Plus simple, mais deux fenêtres sur le même fichier enverraient deux `didOpen` au même serveur, et la mémoire serait doublée, ce qui est inacceptable sur le Mac 8 Go.

**Tech Stack:** `lsp-types`, framing JSON-RPC maison (en-têtes `Content-Length`, ~100 lignes) ou `async-lsp` si l'ADR le préfère, `@codemirror/lsp-client`, `dap-types` (ou types maison), codelldb, js-debug.

**Spec:** cahier §4 (et §2 pour DAP) ; conception de phase à écrire.

## Global Constraints

- Mémoire : sur le Mac 8 Go de référence, le total IDE + serveurs actifs avec un projet Tauri ouvert (rust-analyzer + serveur TypeScript + Tailwind) est mesuré et publié dans `docs/perf/phase2-*.md`. Les serveurs ne démarrent qu'à l'ouverture d'un fichier de leur langage ; un serveur sans document ouvert depuis 10 min est arrêté *(choix de l'assistant)*.
- Aucun serveur n'est installé sans confirmation. L'IDE détecte, propose la commande exacte (ex. `rustup component add rust-analyzer`) et l'exécute dans un terminal visible après accord.
- « Autres langages » (cahier §4.2) : tout serveur LSP se déclare dans `languages.toml` (utilisateur) sans recompiler.
- Un serveur qui plante est redémarré (au plus 3 fois en 3 min), puis signalé avec un bouton « Redémarrer » et son journal.

## Review Focus

1. **Serveur qui plante en boucle** → arrêt après 3 essais et message clair. → test `lsp::supervisor_gives_up_after_three_crashes` (Task 2).
2. **Requête arrivée pendant que le document change** (complétion sur une version périmée) → réponse ignorée ou annulée (`$/cancelRequest`), pas de complétion au mauvais endroit. → test `lsp::stale_response_is_dropped` (Task 1).
3. **Deux fenêtres demandent un survol en même temps** → chaque fenêtre reçoit sa propre réponse. → test `lsp::ids_are_remapped_per_client` (Task 1).
4. **Fichier hors de tout projet ouvert** (ex. ouvert depuis un autre dossier) → pas de serveur démarré à la racine du disque. → test `lsp::root_detection_requires_marker` (Task 2).
5. **Projet monorepo** (plusieurs `Cargo.toml` / `package.json`) → un serveur par racine détectée, pas un par fichier. → test `lsp::root_detection_picks_nearest_workspace_root` (Task 2).

---

### Task 1: Multiplexeur LSP (crate `absinthe-lsp`)

**Interfaces :** `pub struct ServerHandle` ; `pub struct Mux { ... }` avec `client_message(client: ClientId, msg: Value) -> Option<Value>` (renvoie une réponse locale pour `initialize` : les capacités du serveur déjà initialisé), `server_message(msg: Value) -> Vec<(Target, Value)>` (`Target = Client(ClientId) | AllClients`), `doc_opened/changed/closed(doc: &Document)` qui produisent les notifications à envoyer au serveur.
- [ ] Tests : `ids_are_remapped_per_client`, `client_didopen_is_swallowed`, `diagnostics_broadcast_to_all_clients`, `stale_response_is_dropped`, `initialize_answered_from_cache_for_second_client`.

### Task 2: Superviseur de serveurs et registre de langages

**Interfaces :** `languages.toml` (défauts embarqués + fichier utilisateur) : `[[server]] id, command, args, languages = ["rust"], file_globs, root_markers = ["Cargo.toml"], init_options`. `pub fn find_root(file: &Path, markers: &[&str], workspace_root: &Path) -> Option<PathBuf>`. Superviseur : démarrage paresseux, redémarrage borné, arrêt après inactivité, journal stderr consultable (panneau « Sortie »).
- [ ] Tests : `root_detection_requires_marker`, `root_detection_picks_nearest_workspace_root`, `supervisor_gives_up_after_three_crashes`, `idle_server_is_stopped`.
- [ ] Défauts : rust-analyzer ; `typescript-language-server` (ou `vtsls`, à trancher dans la conception) ; `vscode-langservers-extracted` (HTML, CSS, JSON, ESLint) ; `@tailwindcss/language-server` ; `slint-lsp` ; `taplo` (TOML).
- [ ] Détection de présence + proposition d'installation confirmée.

### Task 3: Fonctions d'édition dans l'interface

- [ ] Transport `@codemirror/lsp-client` → commandes Tauri `lsp_send(client, msg)` / événement `lsp-message`. Activer : diagnostics (soulignés + marges), complétion, survol (documentation), aide à la signature, aller à la définition / implémentation / type, rechercher les références (panneau « Références »), renommer, actions de code et corrections rapides, formatage (à la demande + à l'enregistrement, désactivable par langage), coloration sémantique, indices en ligne (rust-analyzer).
- [ ] Panneau « Problèmes » (tous les diagnostics du projet, filtrables) ; barre d'état : état des serveurs.
- [ ] **Vérifier** : projet Tauri réel (Rust + React) — chaque fonction sur un fichier `.rs` et un `.tsx`.

### Task 4: Rust et Cargo

- [ ] Tâches Cargo (`build`, `run`, `test`, `bench`, `clippy`, `fmt`) lancées dans un terminal du cœur avec `--message-format=json-diagnostic-rendered-ansi` pour `build/clippy` : diagnostics remontés dans « Problèmes ». Clippy comme vérificateur de rust-analyzer (`check.command = "clippy"`, réglage).
- [ ] « Exécuter / Tester » au-dessus des `fn main` et `#[test]` via `experimental/runnables` de rust-analyzer.
- [ ] Test : `cargo_json::parses_compiler_message` (fixture réelle).

### Task 5: TypeScript, Next.js, Tailwind, ESLint, Prettier

- [ ] Résolution de la version de TypeScript du projet (`node_modules/typescript`) ; ESLint via son serveur ; Prettier via `prettier --stdin-filepath` du projet s'il est installé (formatage prioritaire sur celui du serveur TS quand une config Prettier existe) *(choix de l'assistant)*.
- [ ] Next.js : navigation des routes — panneau listant les routes `app/` et `pages/` (détection par l'arborescence) ; ouverture du fichier de la route.
- [ ] Test : `next_routes::lists_app_and_pages_routes` (fixture d'arborescence).

### Task 6: Slint

- [ ] `slint-lsp` : diagnostics, complétion, coloration sémantique pour `.slint` ; navigation Rust → `.slint` (`slint::include_modules!` / `slint!{}`) via les liens du serveur ; aperçu en direct via la commande `slint/showPreview` (fenêtre d'aperçu du serveur) ; tâche « Valider » (`slint-compiler`).
- [ ] **Vérifier** sur un projet Slint réel.

### Task 7: Débogage (DAP, crate `absinthe-dap`)

*(choix de l'assistant : placé ici car le cahier ne le rattache à aucune phase.)*
- [ ] Client DAP dans le cœur (sessions indépendantes des fenêtres) ; adaptateurs : **codelldb** (Rust, Windows et macOS), **js-debug** (Node/Next.js). Points d'arrêt dans la marge de l'éditeur (persistés par projet), panneaux Variables, Pile d'appels, Console de débogage, barre de contrôle (continuer, pas à pas, arrêter).
- [ ] Configurations de lancement dans `.absinthe/launch.toml` (créées avec confirmation), génération automatique pour une cible Cargo.
- [ ] Tests : `dap::breakpoints_survive_document_edit_shift` (le point d'arrêt suit la ligne quand on insère au-dessus), `dap::session_survives_window_close`.

### Task 8: Mesures et point de passage
- [ ] Mémoire et latence de complétion (p95 du clic à l'affichage) sur un projet Tauri de taille réelle, Windows + Mac 8 Go ; `docs/perf/phase2-*.md` ; liste de vérification `docs/checklists/phase2.md`.
