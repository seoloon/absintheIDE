# Phase 1 — Fondations : plan d'implémentation

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.
>
> **Statut : provisoire.** À relire après la Phase 0 (voir `README.md`, règle de révision). Points qui dépendent directement des ADR de la Phase 0 : stratégie de glisser entre fenêtres (Task 6), thème dockview (Task 5), budgets (Task 12).

**Goal:** Une application Tauri utilisable au quotidien sur Windows et macOS : plusieurs projets, docking multi-fenêtres et multi-écrans, éditeur synchronisé entre fenêtres, terminaux, persistance.

**Architecture:** Le crate `absinthe-core` (sans Tauri) détient l'état : projets, fenêtres, panneaux, documents (ropey), terminaux. `src-tauri` expose ce cœur sous forme de commandes et relaie ses événements via `EventSink`. Chaque fenêtre est une vue React (dockview + CodeMirror 6 + xterm.js) qui gère la géométrie interne et délègue tout le reste au cœur.

**Tech Stack:** Rust 1.100, Tauri 2.13, tokio, ropey, notify, portable-pty, serde/serde_json, `tauri-plugin-single-instance`, `tauri-plugin-dialog`, React 19, Vite, Tailwind v4, `@coresys/cscl-ui` (git, tag figé), dockview 8, CodeMirror 6 (`@codemirror/collab`), `@xterm/xterm` 6.

**Spec:** `docs/superpowers/specs/2026-12-02-phase0-1-fondations-design.md`

## Global Constraints

- Windows et macOS : CI verte sur les deux ; point de passage de l'auteur sur son Mac 8 Go avec deux écrans en fin de phase.
- Budgets (spec §6) : démarrage < 1,5 s ; repos < 300 Mo ; +< 80 Mo par fenêtre ; frappe p95 < 16 ms (100 000 lignes) ; `cat` 50 Mo sans tâche longue > 100 ms.
- Pas de fenêtre principale. Fermer une fenêtre envoie ses panneaux dans la dernière fenêtre active **du même projet** ; terminaux jamais tués par un déplacement.
- Dernière fenêtre fermée : Windows → quitter ; macOS → l'application reste active. Quitter demande confirmation s'il y a des documents modifiés ou des terminaux avec un processus enfant actif.
- Une seule instance. Ouvrir un projet alors qu'une fenêtre est ouverte → choix « Dans cette fenêtre » / « Dans une nouvelle fenêtre ». « Dans cette fenêtre » ferme le projet courant de la fenêtre (toutes ses fenêtres), avec confirmation si nécessaire.
- Écritures de fichiers atomiques (temporaire + renommage) ; fin de ligne (LF/CRLF) et BOM UTF-8 préservés à l'enregistrement.
- Hors phase : LSP, Git, palette `Ctrl/Cmd+K`, recherche dans le projet, dispositions nommées, hot exit, validation Linux.
- Toutes les fenêtres : `drag_drop_enabled(false)`.

## Review Focus

1. **Fichier modifié sur disque pendant qu'il est modifié dans l'IDE** : l'utilisateur choisit ; jamais d'écrasement silencieux. → test `document::external_change_on_dirty_doc_is_conflict` (Task 8).
2. **Écran débranché entre deux sessions** : la fenêtre réapparaît entièrement visible sur un écran présent. → test `windows::clamp_*` (Task 4).
3. **Fichier de persistance corrompu ou d'une version future** : disposition par défaut, ancien fichier conservé en `.bak`, pas de crash. → test `persist::corrupt_file_falls_back` (Task 3).
4. **Deux fenêtres tapent dans le même document en même temps** : les deux convergent vers le même texte. → test `document::concurrent_pushes_converge` (Task 8).
5. **Fichier non UTF-8 ou binaire ouvert** : message clair, pas de corruption à l'enregistrement. → test `document::non_utf8_is_refused` (Task 8).

---

### Task 1: Espace de travail du dépôt et CI

**Files:** `Cargo.toml` (workspace), `crates/core/`, `src-tauri/`, `ui/`, `.github/workflows/ci.yml`, `.gitignore`, `rust-toolchain.toml` (1.100)

- [ ] Créer le workspace avec `absinthe-core` (lib vide + test trivial), l'app Tauri `src-tauri` (identifiant `dev.coresys.absinthe`) et `ui/` (Vite React TS, Tailwind v4, cscl-ui épinglé au tag validé en Phase 0). Ajouter `tauri-plugin-single-instance` : une seconde instance transmet ses arguments (chemin de projet éventuel) à la première puis quitte.
- [ ] CI : matrice `windows-latest` + `macos-latest` : `cargo test --workspace`, `cargo clippy -- -D warnings`, `pnpm -C ui typecheck`, `pnpm tauri build --no-bundle`.
- [ ] **Vérifier** : CI verte sur les deux ; lancer l'app deux fois → une seule fenêtre.
- [ ] Commit `chore: workspace, app tauri et CI windows/macos`

### Task 2: Modèle du cœur, événements et Fs

**Files:** `crates/core/src/{lib,app,registry,events,fs}.rs`

**Interfaces (Produces) :**
```rust
// events.rs
pub trait EventSink: Send + Sync { fn to_window(&self, window: &WindowId, ev: CoreEvent); fn to_all(&self, ev: CoreEvent); }
#[derive(Serialize, Clone, Debug)] #[serde(tag = "type", rename_all = "camelCase")]
pub enum CoreEvent { PanelAdded { panel: PanelInfo, drop: Option<DropTarget> }, PanelRemoved { id: PanelId }, DocChanged { doc: DocId, version: u64 }, DocStatus { doc: DocId, dirty: bool, conflict: bool }, FsChanged { workspace: WorkspaceId, paths: Vec<String> }, WindowCloseRequested { id: WindowId } }
// app.rs
pub struct App { /* workspaces: HashMap<WorkspaceId, Workspace> */ }
pub struct Workspace { pub id: WorkspaceId, pub root: PathBuf, /* windows, registry, documents, terminals */ }
// fs.rs
#[async_trait] pub trait Fs: Send + Sync {
  async fn read(&self, p: &Path) -> io::Result<Vec<u8>>;
  async fn write_atomic(&self, p: &Path, data: &[u8]) -> io::Result<()>;
  async fn read_dir(&self, p: &Path) -> io::Result<Vec<DirEntry>>; // DirEntry { name, is_dir, is_symlink }
  async fn rename(&self, from: &Path, to: &Path) -> io::Result<()>;
  async fn remove(&self, p: &Path) -> io::Result<()>; // vers la corbeille système (crate `trash`) pour LocalFs
  async fn create_dir(&self, p: &Path) -> io::Result<()>;
}
pub struct LocalFs;
```
`registry.rs` : reprend le `Registry` validé en Phase 0 (mêmes tests), avec les identifiants typés `PanelId`, `WindowId` (newtypes `String`), un registre **par** `Workspace`.

- [ ] Tests : ceux du registre de Phase 0 + `close_window_moves_panels_to_fallback_in_same_workspace` + `fs::write_atomic_replaces_whole_file` (écriture interrompue simulée : le fichier temporaire existe, l'original est intact) .
- [ ] Commit `feat(core): modele app/workspace, evenements, fs`

### Task 3: Persistance

**Files:** `crates/core/src/persist.rs`

**Interfaces :** `pub struct Store { dir: PathBuf }` ; `load_recent() -> Vec<RecentProject>` ; `save_recent(&[RecentProject])` ; `load_layout(root: &Path) -> Option<WorkspaceLayout>` ; `save_layout(root, &WorkspaceLayout)`. Fichiers : `<app_data>/recent.json`, `<app_data>/layouts/<sha256(chemin racine canonique)>.json`, champ `"version": 1`. `WorkspaceLayout { windows: Vec<WindowLayout { id, bounds: Bounds, monitor: Option<String>, dock: serde_json::Value, panels: Vec<PanelInfo> }> }`.

- [ ] Tests : `roundtrip`, `corrupt_file_falls_back` (renvoie `None`, crée `.bak`), `future_version_falls_back`, `recent_dedupes_and_caps_at_20`.
- [ ] Commit `feat(core): persistance des dispositions et projets recents`

### Task 4: Fenêtres, écrans et cycle de vie

**Files:** `crates/core/src/windows.rs` (logique pure), `src-tauri/src/windows.rs` (branchement Tauri)

**Interfaces :** `pub fn clamp_to_monitors(b: Bounds, monitors: &[MonitorRect], primary: usize) -> Bounds` ; `pub enum CloseOutcome { MovePanelsTo(WindowId), CloseWorkspace, QuitApp, KeepAppAlive }` ; `pub fn on_window_close(app: &App, w: &WindowId, platform: Platform) -> CloseOutcome`.

- [ ] Tests : `clamp_keeps_visible_window`, `clamp_moves_window_from_missing_monitor_to_primary`, `clamp_shrinks_window_larger_than_monitor`, `close_last_window_of_workspace_with_other_workspaces_open_closes_workspace`, `close_last_window_windows_quits`, `close_last_window_macos_keeps_alive`.
- [ ] Tauri : restauration des fenêtres au lancement (bornes passées par `clamp_to_monitors`), réévaluation sur changement d'écrans (`ScaleFactorChanged` / `Moved` + relecture de `available_monitors`), suivi du focus, confirmation de sortie (`ConfirmDialog` cscl-ui) quand nécessaire. Barre de titre macOS : état `TrafficLights` indexé par fenêtre (ou version cscl-ui corrigée).
- [ ] Commit `feat: fenetres, ecrans et cycle de vie`

### Task 5: Interface de base (workbench)

**Files:** `ui/src/workbench/{Workbench,TitleBar,sync,theme}.tsx|ts`, `ui/src/workbench/dockview-theme.css`

- [ ] `Workbench` par fenêtre (`?window=<id>`), `bindWindow` repris de la Phase 0 (`panel-added` / `panel-removed`), envoi de `dock.toJSON()` au cœur après 500 ms sans changement (`save_window_dock`), réinitialisation de la disposition (menu « Fenêtre > Réinitialiser la disposition »).
- [ ] Thème clair/sombre (cscl-ui) appliqué à dockview, CodeMirror et xterm ; préférence persistée.
- [ ] **Vérifier** manuellement : diviser, grouper, redimensionner, fermer, relancer → disposition identique.
- [ ] Commit `feat(ui): workbench, theme, synchronisation de disposition`

### Task 6: Déplacement entre fenêtres

Selon l'ADR 0004 de la Phase 0 : **A** (glisser-déposer entre fenêtres, stratégie retenue) ou **B** (détacher + « Envoyer vers la fenêtre… »). Dans les deux cas, le menu « Envoyer vers la fenêtre… » est livré (accessible au clavier).

- [ ] Reprendre le code de la Phase 0 validé, avec les tests de registre ; le glisser n'est autorisé qu'entre fenêtres **du même projet** (refus visuel sinon).
- [ ] **Vérifier** : les trois scénarios de la Task 6 de Phase 0 + glisser vers une fenêtre d'un autre projet → refusé.
- [ ] Commit `feat: deplacement de panneaux entre fenetres`

### Task 7: Projets et arborescence

**Files:** `crates/core/src/project.rs`, `crates/core/src/watch.rs`, `ui/src/files/{FileTree,OpenProjectDialog}.tsx`

**Interfaces :** commandes `open_project(path, target: "thisWindow" | "newWindow", window)`, `list_dir(workspace, path) -> Vec<DirEntry>` (dossiers d'abord, ordre naturel, fichiers cachés affichés mais grisés ; `.git`, `node_modules`, `target` repliés par défaut), `create_file`, `create_dir`, `rename_path`, `delete_path` (corbeille, confirmation). `watch.rs` : `notify` par projet, événements regroupés toutes les 100 ms → `FsChanged`.

- [ ] Tests : `list_dir_sorts_dirs_first_natural_order`, `watch_debounces_burst_into_one_event`.
- [ ] UI : `TreeView` cscl-ui, chargement paresseux des dossiers, accueil (projets récents) quand aucun projet n'est ouvert, dialogue « Dans cette fenêtre / Nouvelle fenêtre ».
- [ ] Commit `feat: projets, arborescence et surveillance des fichiers`

### Task 8: Documents (cœur)

**Files:** `crates/core/src/document.rs`, `crates/core/src/changeset.rs`

**Interfaces :**
- `changeset.rs` : applique le format JSON de `ChangeSet.toJSON()` de CodeMirror (tableau où un nombre = longueur conservée, `[n, ...lignes]` = remplacement de n caractères par les lignes insérées) sur un `Rope`. Les positions CodeMirror sont en **unités UTF-16** : conversion via `Rope::utf16_cu_to_char`.
- `document.rs` : `struct Document { path, rope, version: u64, updates: Vec<Update>, saved_version, line_ending: LineEnding, bom: bool, disk_mtime }` ; `push_updates(base_version, updates) -> Result<u64, Stale>` (modèle `@codemirror/collab` : refuse si `base_version != version`) ; `pull_updates(since) -> Vec<Update>` ; `save(fs)` ; `on_disk_change(fs) -> DiskChange { Reloaded | Conflict }`. Texte normalisé en `\n` en mémoire, fins de ligne d'origine restaurées à l'enregistrement.
- Commandes : `open_document(workspace, path) -> DocSnapshot { id, text, version }`, `push_updates`, `pull_updates`, `save_document`, `resolve_conflict(doc, "keepMine" | "reload")`.

- [ ] Tests : `applies_insert_delete_replace`, `utf16_positions_with_emoji`, `stale_push_is_rejected`, `concurrent_pushes_converge` (deux clients simulés), `preserves_crlf_and_bom_on_save`, `external_change_on_clean_doc_reloads`, `external_change_on_dirty_doc_is_conflict`, `non_utf8_is_refused`.
- [ ] Commit `feat(core): documents autoritaires avec synchronisation collab`

### Task 9: Panneau éditeur

**Files:** `ui/src/editor/{EditorPanel,collab,languages,cmTheme}.ts(x)`

- [ ] CodeMirror 6 + `@codemirror/collab` branché sur `push_updates` / `pull_updates` (tirage déclenché par l'événement `DocChanged`). Langages : Rust, TS/JS/JSX/TSX, JSON, TOML (`@codemirror/legacy-modes`), CSS, HTML, Markdown, YAML ; `.slint` en texte brut (coloration via LSP en Phase 2). Recherche/remplacement dans le fichier, `Ctrl/Cmd+S`, indicateur « modifié » sur l'onglet, bandeau de conflit (garder / recharger).
- [ ] **Vérifier** : même fichier dans deux fenêtres, frappe simultanée → convergence ; latence p95 < 16 ms sur 100 000 lignes.
- [ ] Commit `feat(ui): editeur codemirror synchronise`

### Task 10: Terminaux

**Files:** `crates/core/src/terminal/{mod,scrollback}.rs`, `ui/src/terminal/TerminalPanel.tsx`

- [ ] Reprise de la Phase 0, avec : répertoire = racine du projet ; historique coupé sur une frontière de ligne (test `scrollback_cuts_on_line_boundary`) ; `has_running_child(term) -> bool` via `sysinfo` (le shell a-t-il un processus enfant) pour la confirmation de sortie ; à la réouverture d'un projet, les panneaux terminal sont recréés avec un **nouveau** shell (pas de restauration de processus).
- [ ] Commit `feat: terminaux integres`

### Task 11: Raccourcis de base

**Files:** `ui/src/workbench/keymap.ts`

- [ ] Raccourcis Phase 1, avec `Mod` = Ctrl (Windows) / Cmd (macOS) : enregistrer, fermer l'onglet, onglet suivant/précédent, nouveau terminal, nouvelle fenêtre, ouvrir un projet, rechercher dans le fichier. Le système de raccourcis personnalisables arrive en Phase 3.
- [ ] Commit `feat(ui): raccourcis de base`

### Task 12: Mesures et point de passage

- [ ] Rejouer les mesures de Phase 0 sur l'application réelle (scripts déplacés dans `scripts/perf/`), remplir `docs/perf/phase1-windows.md` et le gabarit macOS, mettre à jour `docs/perf/PROCEDURE-macos.md`.
- [ ] Liste de vérification manuelle `docs/checklists/phase1.md` (docking, multi-écrans, projets multiples, conflits de fichiers, sortie de l'application) à dérouler sur Windows puis par l'auteur sur Mac.
- [ ] Commit `docs(phase1): mesures et liste de verification`
