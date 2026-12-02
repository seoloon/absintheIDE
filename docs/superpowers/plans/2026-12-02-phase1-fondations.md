# Phase 1 — Fondations : plan d'implémentation

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.
>
> **Révisé le 2026-12-02 après la Phase 0** (ADR 0001–0006, `docs/perf/2026-phase0-windows.md`). Démarré à la demande de l'auteur **avant** sa vérification à la souris et ses mesures macOS : le glisser entre fenêtres (approche A) est livré **avec** le repli B, pour que la Phase 1 reste valable quel que soit le résultat.

**Goal:** Une application Tauri utilisable au quotidien sur Windows et macOS : plusieurs projets, docking multi-fenêtres et multi-écrans, éditeur synchronisé entre fenêtres, terminaux, persistance.

**Architecture:** Le crate `absinthe-core` (sans Tauri) détient l'état : projets, fenêtres, panneaux, documents (ropey), terminaux. Il parle à l'interface par le trait `EventSink` et reçoit des sorties terminal par le trait `TermOutput`. `src-tauri` (crate `absinthe`) expose le cœur en commandes, implémente ces traits avec `emit_to` / `Channel`, et gère les fenêtres natives. Chaque fenêtre est une vue React (dockview-react + CodeMirror 6 + xterm.js) qui gère la géométrie interne et délègue tout le reste au cœur. Le prototype `spikes/phase0/` sert de référence : on reprend sa logique validée (registre, terminaux, glisser entre fenêtres, corrections de revue), pas son code jetable.

**Tech Stack:** Rust 1.100 (édition 2024), Tauri 2.13, tokio, async-trait, ropey, notify, portable-pty, sha2, trash, sysinfo, serde/serde_json, `tauri-plugin-single-instance`, `tauri-plugin-dialog` · React 19, Vite 8, Tailwind v4, `@coresys/cscl-ui` (`github:coresys-dev/cscl-ui#v2.1.0`), `dockview-react` 8.11, CodeMirror 6 (`@codemirror/collab`, langages), `@xterm/xterm` 6 + `@xterm/addon-fit` · tests : `cargo test`, `node --test` (TS pur), pilote CDP de `spikes/phase0/scripts/test/` pour les vérifications d'intégration.

**Spec:** `docs/superpowers/specs/2026-12-02-phase0-1-fondations-design.md`

## Global Constraints

- Windows et macOS. CI (`.github/workflows/ci.yml`) écrite pour les deux ; elle ne tournera qu'une fois un remote ajouté. Point de passage de l'auteur sur son Mac 8 Go avec deux écrans en fin de phase.
- Budgets (ADR 0006) : démarrage < 1,5 s ; repos (1 fenêtre, 1 fichier, 1 terminal) < 300 Mo ; +< 80 Mo par fenêtre ; frappe p95 < 16 ms (100 000 lignes) ; terminal 50 Mo sans gel > 100 ms.
- Pas de fenêtre principale. Fermer une fenêtre envoie ses panneaux dans la dernière fenêtre active **du même projet**, sinon dans n'importe quelle autre fenêtre de ce projet ; terminaux jamais tués par un déplacement. Fermer la dernière fenêtre d'un projet ferme le projet (confirmation si documents modifiés ou terminaux avec un processus enfant actif).
- Dernière fenêtre fermée : Windows → quitter ; macOS → l'application reste active (clic sur l'icône du Dock → fenêtre d'accueil).
- Une seule instance. Ouvrir un projet alors que la fenêtre courante a déjà un projet → choix « Dans cette fenêtre » / « Dans une nouvelle fenêtre ». « Dans cette fenêtre » ferme le projet courant de la fenêtre (toutes ses fenêtres), avec confirmation si nécessaire.
- Écritures de fichiers atomiques (temporaire + renommage) ; fin de ligne (LF/CRLF) et BOM UTF-8 préservés à l'enregistrement.
- Sécurité (revue Phase 0, mineur 11) : CSP stricte dans `tauri.conf.json` ; aucune commande ne lit/écrit un chemin hors des racines de projets ouverts ; capacités Tauri minimales.
- Aucun travail bloquant sur le thread principal : toute commande qui touche au disque, aux processus ou crée une fenêtre est `async`.
- Terminal : écritures sérialisées côté interface (`serialWriter`) ; **régulation du flux** PTY ↔ xterm (ADR 0005).
- Coordonnées écran : comparaisons et placements en pixels physiques sous Windows, en points logiques sous macOS (ADR 0004).
- Hors phase : LSP, Git, palette `Ctrl/Cmd+K`, recherche dans le projet, dispositions nommées, hot exit, validation Linux, raccourcis personnalisables.
- Toutes les fenêtres : `disable_drag_drop_handler()`.
- Éditions de fichiers par script : toujours en UTF-8 explicite (leçon Phase 0).

## Review Focus

1. **Fichier modifié sur disque pendant qu'il est modifié dans l'IDE** : l'utilisateur choisit ; jamais d'écrasement silencieux. → test `document::external_change_on_dirty_doc_is_conflict` (Task 7).
2. **Écran débranché entre deux sessions** : la fenêtre réapparaît entièrement visible sur un écran présent. → tests `geometry::clamp_*` (Task 4).
3. **Fichier de persistance corrompu ou d'une version future** : disposition par défaut, ancien fichier conservé en `.bak`, pas de crash. → tests `persist::corrupt_file_falls_back`, `persist::future_version_falls_back` (Task 3).
4. **Deux fenêtres tapent dans le même document en même temps** : convergence. → test `document::concurrent_pushes_converge` (Task 7) + vérification CDP (Task 8).
5. **Fichier non UTF-8 ou binaire ouvert** : message clair, rien n'est corrompu. → test `document::non_utf8_is_refused` (Task 7).

---

### Task 1: Espace de travail, application Tauri, CI

**Files:**
- Create: `Cargo.toml` (workspace : `crates/core`, `src-tauri`), `rust-toolchain.toml` (`channel = "1.100"`), `crates/core/{Cargo.toml,src/lib.rs}`, `src-tauri/` (copie de la structure du spike : `Cargo.toml` paquet `absinthe`, lib `absinthe_lib`, `tauri.conf.json`, `tauri.macos.conf.json`, `capabilities/default.json`, `build.rs`, `icons/`, `src/{main.rs,lib.rs,chrome.rs,chrome/macos.rs}`), `ui/` (Vite React TS : `package.json`, `index.html`, `vite.config.ts`, `tsconfig.json`, `src/{main.tsx,App.tsx,theme.css}`), `.github/workflows/ci.yml`, `.gitattributes` (`*.sh text eol=lf`)
- Modify: `.gitignore` ; supprimer les fichiers parasites `spikes/phase0/0)` et `spikes/phase0/x.id+'` (mineur reporté de la Phase 0)

**Interfaces:**
- Produces: identifiant d'application `dev.coresys.absinthe`, productName `Absinthe`, fenêtre initiale `home` (label) ; `chrome.rs` = module `window` du spike (barre de titre cscl-ui, état `TrafficLights` par label) renommé ; `tauri.conf.json` : `"csp": "default-src 'self'; style-src 'self' 'unsafe-inline'; img-src 'self' data:; connect-src ipc: http://ipc.localhost"`, `frontendDist: "../ui/dist"`, `devUrl: "http://localhost:1420"`, `beforeDevCommand: "pnpm -C ../ui dev"`, `beforeBuildCommand: "pnpm -C ../ui build"`.
- Produces: `tauri-plugin-single-instance` — la seconde instance transmet `argv` à la première (callback : `app.emit_to("home"…)` ignoré pour l'instant, branché en Task 6) puis quitte.
- Produces (ui) : `pnpm test` = `node --test src/**/*.test.ts` ; `pnpm typecheck` = `tsc --noEmit`.

- [ ] **Step 1:** Créer le workspace et le crate `absinthe-core` avec un test trivial `lib::it_builds` (`assert!(true)` n'est pas accepté : tester `absinthe_core::VERSION == env!("CARGO_PKG_VERSION")`).
- [ ] **Step 2:** Créer `ui/` (React, Tailwind v4, cscl-ui, dockview-react, theme.css du spike) et `src-tauri/` ; fenêtre `home` affichant « Aucun projet ouvert » avec la barre de titre cscl-ui.
- [ ] **Step 3:** CI : matrice `windows-latest`, `macos-latest` : `cargo test --workspace`, `cargo clippy --workspace -- -D warnings`, `pnpm -C ui install --frozen-lockfile`, `pnpm -C ui typecheck`, `pnpm -C ui test`, `pnpm -C src-tauri tauri build --no-bundle` (ou `npx tauri build` depuis `src-tauri`).
- [ ] **Step 4: Vérifier** : `cargo test --workspace` → PASS ; `pnpm -C ui typecheck` → OK ; `cargo tauri`-équivalent `pnpm tauri dev` (depuis `ui/`, CLI Tauri en devDependency de `ui`) ouvre la fenêtre ; lancer le binaire deux fois → une seule fenêtre ; capture CDP de la fenêtre.
- [ ] **Step 5: Commit** `chore: workspace, app tauri et CI windows/macos`

### Task 2: Cœur — identifiants, événements, Fs, registre

**Files:**
- Create: `crates/core/src/{ids.rs,events.rs,fs.rs,registry.rs}` ; Modify: `crates/core/src/lib.rs`, `crates/core/Cargo.toml` (serde, serde_json, tokio[fs,rt,macros,sync,time], async-trait, trash, tempfile[dev])

**Interfaces:**
- Produces (`ids.rs`) : newtypes `WindowId(String)`, `PanelId(String)`, `WorkspaceId(u64)`, `DocId(u64)`, `TermId(u32)` — `#[serde(transparent)]`, `Clone, Debug, PartialEq, Eq, Hash, Ord, PartialOrd`, `Display`.
- Produces (`events.rs`) :
```rust
pub trait EventSink: Send + Sync { fn to_window(&self, window: &WindowId, ev: CoreEvent); fn to_all(&self, ev: CoreEvent); }
#[derive(Serialize, Clone, Debug, PartialEq)] #[serde(tag = "type", rename_all = "camelCase")]
pub enum CoreEvent {
  PanelAdded { panel: PanelInfo, drop: Option<DropTarget> },
  PanelRemoved { id: PanelId },
  DocChanged { doc: DocId, version: u64 },
  DocStatus { doc: DocId, dirty: bool, conflict: bool },
  FsChanged { workspace: WorkspaceId, paths: Vec<String> },
}
/// Test double: records every event.
pub struct RecordingSink(pub Mutex<Vec<(Option<WindowId>, CoreEvent)>>);
```
- Produces (`fs.rs`) :
```rust
#[derive(Serialize, Clone, Debug, PartialEq)] #[serde(rename_all = "camelCase")]
pub struct DirEntry { pub name: String, pub is_dir: bool, pub is_symlink: bool }
#[async_trait] pub trait Fs: Send + Sync {
  async fn read(&self, p: &Path) -> io::Result<Vec<u8>>;
  async fn write_atomic(&self, p: &Path, data: &[u8]) -> io::Result<()>;  // temp dans le même dossier + rename
  async fn read_dir(&self, p: &Path) -> io::Result<Vec<DirEntry>>;
  async fn rename(&self, from: &Path, to: &Path) -> io::Result<()>;        // refuse d'écraser une cible existante
  async fn remove_to_trash(&self, p: &Path) -> io::Result<()>;            // crate `trash`
  async fn create_dir(&self, p: &Path) -> io::Result<()>;
  async fn create_file(&self, p: &Path) -> io::Result<()>;                // refuse si existe
}
pub struct LocalFs;
```
- Produces (`registry.rs`) : `PanelKind { Editor { doc: DocId, path: String }, Terminal { term_id: TermId }, Files, Welcome }` (tag `type`, camelCase), `PanelInfo { id: PanelId, title: String, kind: PanelKind }`, `DropTarget { group_id: Option<String>, position: DropPosition }`, `DropPosition { Left, Right, Top, Bottom, Center }` (camelCase), `Registry` avec exactement l'API validée en Phase 0 (`add`, `remove`, `window_of`, `info`, `panels_in`, `move_to -> Result<Moved, String>`, `close_window(window, fallback) -> Vec<PanelInfo>`, `begin_drag`, `end_drag`, `drag`) sur les types `PanelId`/`WindowId`, plus `panels(&self) -> impl Iterator<Item = (&PanelInfo, &WindowId)>`.

- [ ] **Step 1: Tests qui échouent** — `registry` : les 6 tests du spike portés (`move_changes_window`, `move_last_panel_reports_empty_source`, `move_unknown_panel_errors`, `drag_cancel_leaves_panel_in_place`, `close_window_moves_panels_to_fallback`, `remove_forgets_panel`) ; `fs` (avec `tempfile::tempdir`) :
```rust
#[tokio::test] async fn write_atomic_replaces_whole_file() { /* écrit "old", write_atomic "new" → read == "new", aucun fichier temporaire restant dans le dossier */ }
#[tokio::test] async fn rename_refuses_to_overwrite() { /* a et b existent → rename(a,b) Err(AlreadyExists), b intact */ }
#[tokio::test] async fn create_file_refuses_existing() { /* Err(AlreadyExists) */ }
#[tokio::test] async fn read_dir_reports_dirs_and_files() { /* un dossier + un fichier → is_dir correct */ }
#[test] fn panel_kind_serializes_camel_case() { assert_eq!(serde_json::to_value(PanelKind::Terminal { term_id: TermId(3) }).unwrap(), json!({"type":"terminal","termId":3})); }
```
- [ ] **Step 2:** `cargo test -p absinthe-core` → échec (types absents).
- [ ] **Step 3:** Implémenter.
- [ ] **Step 4:** `cargo test -p absinthe-core` → PASS.
- [ ] **Step 5: Commit** `feat(core): identifiants, evenements, fs et registre`

### Task 3: Persistance

**Files:** Create: `crates/core/src/persist.rs` (dépendance `sha2`)

**Interfaces:**
```rust
pub const LAYOUT_VERSION: u32 = 1;
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)] #[serde(rename_all = "camelCase")]
pub struct RecentProject { pub path: String, pub name: String, pub opened_at: u64 }
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)] pub struct Bounds { pub x: f64, pub y: f64, pub w: f64, pub h: f64 }
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)] #[serde(rename_all = "camelCase")]
pub struct SavedPanel { pub id: String, pub kind: SavedPanelKind } // SavedPanelKind { Editor { path }, Terminal, Files, Welcome }
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)] #[serde(rename_all = "camelCase")]
pub struct WindowLayout { pub bounds: Option<Bounds>, pub maximized: bool, pub dock: serde_json::Value, pub panels: Vec<SavedPanel> }
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)] #[serde(rename_all = "camelCase")]
pub struct WorkspaceLayout { pub version: u32, pub windows: Vec<WindowLayout> }
pub struct Store { dir: PathBuf }
impl Store {
  pub fn new(dir: PathBuf) -> Self;
  pub fn load_recent(&self) -> Vec<RecentProject>;                     // fichier absent/corrompu → vide (corrompu → .bak)
  pub fn push_recent(&self, p: RecentProject) -> io::Result<()>;      // dédoublonne par path, plus récent en tête, max 20
  pub fn load_layout(&self, root: &Path) -> Option<WorkspaceLayout>;  // layouts/<sha256 hex du chemin canonique>.json
  pub fn save_layout(&self, root: &Path, l: &WorkspaceLayout) -> io::Result<()>; // écriture atomique
}
```
Sous-fonction pure testable : `fn parse_layout(bytes: &[u8]) -> Option<WorkspaceLayout>` (refuse `version > LAYOUT_VERSION`).

- [ ] **Step 1: Tests qui échouent** : `layout_roundtrip`, `corrupt_file_falls_back` (contenu `{oops` → `None` et `<fichier>.bak` existe), `future_version_falls_back` (`"version": 2` → `None`), `recent_dedupes_and_caps_at_20` (25 ajouts dont un doublon → 20, le doublon une seule fois en tête), `layout_key_is_stable_for_same_root`.
- [ ] **Step 2:** échec · **Step 3:** implémenter · **Step 4:** PASS
- [ ] **Step 5: Commit** `feat(core): persistance des dispositions et projets recents`

### Task 4: Géométrie des fenêtres et glisser (logique pure)

**Files:** Create: `crates/core/src/geometry.rs`

**Interfaces:**
```rust
pub fn clamp_to_monitors(b: Bounds, monitors: &[Bounds], primary: usize) -> Bounds;
pub struct WinRect { pub x: f64, pub y: f64, pub w: f64, pub h: f64, pub scale: f64 }
pub fn cursor_over(cursor: (f64, f64), primary_scale: f64, wins: &[WinRect], per_window_scale: bool) -> bool; // porté du spike
pub enum DragEnd { Ignore, LeaveForDrop, Cancel, Detach }
pub fn drag_end(drag_is_ours: bool, over_window: bool, button_down: bool) -> DragEnd;                        // porté du spike
pub fn pick_fallback(focus: &[WindowId], candidates: &[WindowId], closing: &WindowId) -> Option<WindowId>;   // candidats = fenêtres du même projet
```
Règle `clamp_to_monitors` : si au moins 100×50 px du haut de la fenêtre (barre de titre) sont visibles sur un écran, garder la position ; sinon centrer sur l'écran `primary` ; dans tous les cas réduire `w`/`h` à la taille de l'écran retenu.

- [ ] **Step 1: Tests qui échouent** : `clamp_keeps_visible_window`, `clamp_moves_window_from_missing_monitor_to_primary` (fenêtre à x=3000 alors qu'il ne reste qu'un écran 0..1920 → centrée sur cet écran), `clamp_shrinks_window_larger_than_monitor`, `clamp_keeps_window_on_secondary_monitor`, + les 7 tests du spike (`mixed_dpi_*`, `same_space_on_windows`, `esc_with_cursor_over_desktop_cancels`, `release_over_desktop_detaches`, `release_over_a_window_leaves_drag_for_its_drop`, `drag_already_consumed_is_ignored`) + `fallback_*` (3).
- [ ] **Step 2:** échec · **Step 3:** implémenter · **Step 4:** PASS
- [ ] **Step 5: Commit** `feat(core): geometrie des fenetres et decisions de glisser`

### Task 5: Modèle App/Workspace et cycle de vie

**Files:** Create: `crates/core/src/app.rs`

**Interfaces:**
```rust
pub struct Workspace { pub id: WorkspaceId, pub root: PathBuf, pub name: String, pub registry: Registry, pub windows: Vec<WindowId> }
pub struct App { /* workspaces: BTreeMap<WorkspaceId, Workspace>, window_ws: HashMap<WindowId, Option<WorkspaceId>>, focus: Vec<WindowId>, seq */ }
pub enum CloseOutcome { MovePanelsTo(WindowId), CloseWorkspace(WorkspaceId), CloseWindowOnly }
pub enum Platform { Windows, MacOs, Other }
impl App {
  pub fn new() -> Self;
  pub fn new_window_id(&mut self) -> WindowId;                                  // "w1", "w2"…
  pub fn register_window(&mut self, w: WindowId, ws: Option<WorkspaceId>);
  pub fn forget_window(&mut self, w: &WindowId);
  pub fn focus(&mut self, w: &WindowId);
  pub fn open_workspace(&mut self, root: PathBuf) -> WorkspaceId;              // même racine déjà ouverte → id existant
  pub fn workspace_of(&self, w: &WindowId) -> Option<WorkspaceId>;
  pub fn workspace_by_root(&self, root: &Path) -> Option<WorkspaceId>;
  pub fn workspace(&self, id: WorkspaceId) -> Option<&Workspace>;  pub fn workspace_mut(&mut self, id: WorkspaceId) -> Option<&mut Workspace>;
  pub fn close_workspace(&mut self, id: WorkspaceId) -> Option<Workspace>;
  pub fn windows(&self) -> Vec<WindowId>;
  pub fn on_window_close(&self, w: &WindowId) -> CloseOutcome;  // fenêtre de projet avec autre fenêtre du même projet → MovePanelsTo(pick_fallback) ; dernière fenêtre du projet → CloseWorkspace ; fenêtre sans projet → CloseWindowOnly
  pub fn new_panel_id(&mut self) -> PanelId;                    // "p1"…
}
pub fn quits_when_no_window(platform: Platform) -> bool;        // Windows/Other: true, MacOs: false
```

- [ ] **Step 1: Tests qui échouent** : `opening_same_root_twice_returns_same_workspace`, `close_window_with_sibling_moves_panels_to_last_focused_sibling`, `close_window_of_other_project_is_not_a_fallback` (deux projets, chacun une fenêtre → fermer celle de A = `CloseWorkspace(A)`), `close_last_window_of_workspace_closes_workspace`, `close_home_window_closes_window_only`, `quits_when_no_window_depends_on_platform`.
- [ ] **Step 2:** échec · **Step 3:** implémenter · **Step 4:** PASS
- [ ] **Step 5: Commit** `feat(core): modele app/workspace et cycle de vie`

### Task 6: Fenêtres natives, projets, workbench

**Files:**
- Create: `src-tauri/src/{state.rs,sink.rs,windows.rs,projects.rs}`, `ui/src/workbench/{Workbench.tsx,Toolbar.tsx,ThemeToggle.tsx,dock.ts,dockview-theme.css,Home.tsx}`, `ui/src/dock/{types.ts,sync.ts,Tab.tsx,crossWindowDnd.ts}`, `ui/src/files/{FileTree.tsx,OpenProjectPrompt.tsx}`, `crates/core/src/project.rs`
- Modify: `src-tauri/src/lib.rs`

**Interfaces:**
- `state.rs` : `pub struct Core { pub app: Mutex<App>, pub store: Store, pub fs: Arc<dyn Fs>, pub sink: Arc<dyn EventSink> }` (géré par Tauri).
- `sink.rs` : `TauriSink(AppHandle)` implémente `EventSink` via `emit_to(label, "core", ev)` / `emit("core", ev)` — **un seul nom d'événement** `"core"`, discriminé par `type`.
- `project.rs` (cœur, pur) : `pub fn sort_entries(v: &mut Vec<DirEntry>)` (dossiers d'abord, ordre naturel insensible à la casse : `file2` avant `file10`) ; `pub fn is_within(root: &Path, p: &Path) -> bool` (après normalisation des `..`, refuse les chemins hors racine).
- Commandes (toutes `async`) : `list_panels(window) -> Vec<PanelInfo>`, `add_panel(window, kind)`, `close_panel(id)` (retire sous verrou puis tue le terminal hors verrou), `move_panel(id, to, drop)`, `new_window() -> WindowId` (même projet que la fenêtre appelante), `begin_panel_drag(id)`, `drop_panel_here(window, drop)`, `end_panel_drag_outside(id)` (logique Task 4, refus entre projets différents : `drop_panel_here` ignore un panneau d'un autre projet), `window_info(window) -> { workspace: Option<{ id, name, root }> }`, `recent_projects()`, `pick_and_open_project(window, target: "thisWindow" | "newWindow")`, `open_project(path, window, target)`, `check_close_workspace(id) -> CloseCheck { dirty: Vec<String>, running: Vec<String> }`, `list_dir(workspace, path)`, `create_file`, `create_dir`, `rename_path`, `delete_path` (corbeille) — chaque chemin validé par `is_within`.
- Fenêtres : créées masquées, placées (bornes restaurées passées par `clamp_to_monitors`, espace physique sous Windows / logique sous macOS), puis montrées. `on_window_event` : `Focused` → `App::focus` ; `CloseRequested` → `on_window_close` : `MovePanelsTo` → déplacer + `PanelAdded` ; `CloseWorkspace` → si `check_close_workspace` non vide, `prevent_close` et émettre `CoreEvent::ConfirmClose { workspace }` (variante ajoutée à `CoreEvent`) ; la fenêtre affiche `useDialogs().confirm` puis appelle `close_workspace(id, force: true)` ; `Destroyed` → `forget_window`, puis si plus aucune fenêtre et `quits_when_no_window` → `app.exit(0)`. macOS : `RunEvent::ExitRequested { code: None }` → `prevent_exit()` ; `RunEvent::Reopen` sans fenêtre → fenêtre `home`.
- Single-instance : `argv[1]` (chemin) → `open_project(path, None, "newWindow")`.
- Sauvegarde de la disposition : la vue envoie `save_window_dock(window, dock_json)` 500 ms après le dernier changement ; le cœur écrit `WorkspaceLayout` (bornes + dock + panneaux) via `Store` (async, hors thread principal). Réouverture d'un projet : `load_layout` → recrée fenêtres et panneaux (éditeurs rouverts, terminaux recréés avec un **nouveau** shell) ; sinon disposition par défaut : arborescence à gauche, accueil à droite.
- UI : `Home` (aucun projet : bouton « Ouvrir un dossier » + projets récents) ; `OpenProjectPrompt` (`useDialogs().confirm` avec `altLabel` : « Dans cette fenêtre » / « Nouvelle fenêtre ») ; `FileTree` = `TreeView` cscl-ui, chargement paresseux via `list_dir`, `.git`/`node_modules`/`target` repliés, menu contextuel (nouveau fichier/dossier, renommer, supprimer avec confirmation) ; `sync.ts` et `crossWindowDnd.ts` repris du spike (événement unique `"core"`) ; `Tab.tsx` : « Envoyer vers la fenêtre… » limité aux fenêtres du même projet ; après une action de barre d'outils, rendre le focus au panneau actif.

- [ ] **Step 1: Tests qui échouent** (cœur) : `project::sort_entries_dirs_first_natural_order`, `project::is_within_rejects_parent_escape` (`root/../etc` → false, `root/src/a.rs` → true).
- [ ] **Step 2:** échec · **Step 3:** implémenter cœur + commandes + UI · **Step 4:** `cargo test --workspace` PASS, `pnpm -C ui typecheck` OK.
- [ ] **Step 5: Vérifier (CDP)** : ouvrir un projet depuis l'accueil (commande `open_project` via CDP), arborescence affichée ; ouvrir un 2ᵉ projet « Nouvelle fenêtre » → deux fenêtres, deux projets ; « Envoyer vers la fenêtre… » ne propose que les fenêtres du même projet ; fermer puis rouvrir un projet → disposition restaurée ; relancer l'application avec un chemin en argument pendant qu'elle tourne → le projet s'ouvre dans l'instance existante.
- [ ] **Step 6: Commit** `feat: fenetres natives, projets et workbench`

### Task 7: Documents (cœur)

**Files:** Create: `crates/core/src/{changeset.rs,document.rs}` (dépendance `ropey`)

**Interfaces:**
- `changeset.rs` : `pub fn apply(rope: &mut Rope, changes: &serde_json::Value) -> Result<(), ChangeError>` — format de `ChangeSet.toJSON()` de CodeMirror : tableau de sections ; un nombre `n` = `n` unités conservées ; `[n, l1, l2, …]` = remplacer `n` unités par les lignes `l1\nl2…`. Positions en **unités UTF-16** (`Rope::utf16_cu_to_char`). Erreur si la longueur totale ne correspond pas au document.
- `document.rs` :
```rust
pub enum LineEnding { Lf, CrLf }
pub struct Update { pub client_id: String, pub changes: serde_json::Value }   // sérialisé { clientID, changes } comme @codemirror/collab
pub struct DocSnapshot { pub id: DocId, pub text: String, pub version: u64 }
pub struct Document { /* path, rope, updates: Vec<Update>, saved_version, line_ending, bom, disk_hash: [u8;32], conflict */ }
impl Document {
  pub fn from_bytes(id: DocId, path: PathBuf, bytes: &[u8]) -> Result<Self, DocError>; // NonUtf8 si invalide ; BOM retiré et mémorisé ; CRLF détecté et normalisé en \n
  pub fn snapshot(&self) -> DocSnapshot;
  pub fn version(&self) -> u64;                        // = updates.len()
  pub fn push(&mut self, base: u64, updates: Vec<Update>) -> Result<u64, Stale>; // refuse si base != version
  pub fn pull(&self, since: u64) -> Vec<Update>;
  pub fn is_dirty(&self) -> bool;
  pub fn bytes_for_save(&self) -> Vec<u8>;             // \n → fin de ligne d'origine, BOM remis
  pub fn mark_saved(&mut self, written: &[u8]);        // saved_version = version, disk_hash = sha256(written)
  pub fn on_disk(&mut self, bytes: &[u8]) -> DiskChange; // Unchanged (même hash) | Reloaded (pas modifié : ajoute une Update client "disk" remplaçant tout) | Conflict
  pub fn resolve_conflict(&mut self, keep_mine: bool, disk: &[u8]);
}
pub struct Documents { /* par chemin canonique : un seul Document par fichier et par projet */ }
```
- Commandes (Task 8) : `open_document(workspace, path) -> DocSnapshot`, `push_updates(doc, version, updates) -> bool`, `pull_updates(doc, version) -> Vec<Update>`, `save_document(doc)`, `resolve_conflict(doc, keepMine)`.

- [ ] **Step 1: Tests qui échouent** : `changeset::applies_insert_delete_replace`, `changeset::utf16_positions_with_emoji` (doc `"a😀b"`, insérer `"x"` en position 3 (après l'emoji, 2 unités UTF-16) → `"a😀xb"`), `changeset::length_mismatch_is_error`, `document::stale_push_is_rejected`, `document::concurrent_pushes_converge` (client A pousse sur v0 → ok ; client B pousse sur v0 → Stale ; B tire, rebase (simulé : B rejoue son insertion décalée) et pousse sur v1 → ok ; texte final contient les deux), `document::preserves_crlf_and_bom_on_save`, `document::external_change_on_clean_doc_reloads`, `document::external_change_on_dirty_doc_is_conflict`, `document::own_save_is_not_an_external_change`, `document::non_utf8_is_refused`.
- [ ] **Step 2:** échec · **Step 3:** implémenter · **Step 4:** PASS
- [ ] **Step 5: Commit** `feat(core): documents autoritaires avec synchronisation collab`

### Task 8: Panneau éditeur et surveillance des fichiers

**Files:** Create: `crates/core/src/watch.rs`, `src-tauri/src/documents.rs`, `ui/src/editor/{EditorPanel.tsx,collab.ts,languages.ts,cmTheme.ts,latency.ts}`, `ui/src/lib/{stats.ts,stats.test.ts}` (repris du spike)

**Interfaces:**
- `watch.rs` : `pub struct Debouncer { window: Duration, pending: BTreeSet<PathBuf>, first: Option<Instant> }` avec `push(&mut self, p: PathBuf, now: Instant)` et `take_ready(&mut self, now: Instant) -> Option<Vec<PathBuf>>` (rend tout ce qui est en attente quand `now - first >= window`, 100 ms) ; branchement `notify` (un watcher récursif par projet) → `FsChanged` + `Document::on_disk` pour les documents ouverts.
- `collab.ts` : extension `@codemirror/collab` (`collab({ startVersion, clientID })`) ; boucle : sur changement local `sendableUpdates` → `push_updates` (sérialisé, une poussée à la fois) ; sur événement `DocChanged` ou après un refus → `pull_updates` → `receiveUpdates`.
- `languages.ts` : `languageFor(path) -> Extension[]` : Rust, TS/JS/JSX/TSX, JSON, CSS, HTML, Markdown, YAML (`@codemirror/legacy-modes` pour TOML), `.slint` texte brut.
- `EditorPanel` : `Ctrl/Cmd+S` → `save_document` ; titre d'onglet suffixé `●` si modifié (événement `DocStatus`) ; bandeau de conflit (« Garder ma version » / « Recharger ») ; recherche/remplacement CodeMirror ; sonde de latence avec **double `requestAnimationFrame`** (mineur Phase 0).

- [ ] **Step 1: Tests qui échouent** : `watch::debounces_burst_into_one_batch`, `watch::nothing_ready_before_window`, + `stats.test.ts` repris.
- [ ] **Step 2:** échec · **Step 3:** implémenter · **Step 4:** PASS
- [ ] **Step 5: Vérifier (CDP)** : même fichier ouvert dans deux fenêtres ; frappes injectées alternativement dans les deux → textes identiques ; enregistrer → fichier sur disque identique, CRLF conservé sur un fichier CRLF ; modifier le fichier par script pendant qu'il est propre → rechargé ; pendant qu'il est modifié → bandeau de conflit ; fichier binaire → message, pas d'onglet éditeur ; latence p95 < 16 ms sur 100 000 lignes (build release).
- [ ] **Step 6: Commit** `feat: editeur codemirror synchronise et surveillance des fichiers`

### Task 9: Terminaux avec régulation du flux

**Files:** Create: `crates/core/src/terminal/{mod.rs,scrollback.rs,flow.rs}`, `src-tauri/src/terminals.rs`, `ui/src/terminal/{TerminalPanel.tsx,xtermTheme.ts}`, `ui/src/lib/{serialWriter.ts,serialWriter.test.ts}` (repris)

**Interfaces:**
- `scrollback.rs` : API du spike + coupe sur frontière de ligne : `snapshot()` commence après le premier `\n` si le tampon a déjà débordé.
- `flow.rs` : `pub struct Flow { unacked: u64, high: u64, low: u64, paused: bool }` ; `Flow::new(high = 512 KiB, low = 128 KiB)` ; `on_sent(&mut self, n) -> bool` (true = mettre en pause : `unacked >= high`) ; `on_ack(&mut self, n) -> bool` (true = reprendre : était en pause et `unacked <= low`) ; `reset()` (rattachement d'une fenêtre).
- `mod.rs` : `pub trait TermOutput: Send { fn send(&self, bytes: Vec<u8>) -> bool; }` ; `Terminals` (API du spike : `spawn(cwd, cols, rows) -> TermId`, `attach(id, Box<dyn TermOutput>)`, `write`, `resize`, `kill`, `ack(id, n)`, `bytes(id)`, `has_running_child(id) -> bool` via `sysinfo`) ; le lecteur attend sur un `Condvar` quand `Flow` est en pause **et** qu'une fenêtre est attachée ; sans fenêtre attachée, il ne fait que remplir l'historique.
- `src-tauri/src/terminals.rs` : `ChannelOutput(Channel<InvokeResponseBody>)` implémente `TermOutput` (octets bruts) ; commandes `async` : `spawn_terminal(workspace, cols, rows)` (cwd = racine du projet ; shell : `powershell.exe` sous Windows, `$SHELL` sinon `/bin/zsh`), `attach_terminal`, `write_terminal`, `resize_terminal`, `ack_terminal(id, bytes)`, `terminal_bytes`.
- `TerminalPanel` : `term.write(data, () => ackBatch(data.byteLength))` (accusés regroupés tous les 64 Ko) ; `write` dans `try/catch` ; saisie via `serialWriter`.

- [ ] **Step 1: Tests qui échouent** : `scrollback::keeps_everything_under_capacity`, `scrollback::caps_at_capacity`, `scrollback::single_push_larger_than_capacity`, `scrollback::cuts_on_line_boundary_after_overflow`, `flow::pauses_at_high_watermark`, `flow::resumes_below_low_watermark`, `flow::reset_clears_unacked`, + `serialWriter.test.ts` repris.
- [ ] **Step 2:** échec · **Step 3:** implémenter · **Step 4:** PASS
- [ ] **Step 5: Vérifier (CDP, release)** : terminal dans le dossier du projet ; `ping` qui survit au déplacement entre fenêtres ; 50 Mo affichés avec gel max < 100 ms et **dernière ligne présente** ; octets reçus ≥ taille du fichier.
- [ ] **Step 6: Commit** `feat: terminaux integres avec regulation du flux`

### Task 10: Raccourcis de base

**Files:** Create: `ui/src/workbench/{keymap.ts,keymap.test.ts}`

**Interfaces:** `matchShortcut(e: { key: string; ctrlKey: boolean; metaKey: boolean; shiftKey: boolean; altKey: boolean }, isMac: boolean) -> ShortcutId | null` avec `ShortcutId = "save" | "closeTab" | "nextTab" | "prevTab" | "newTerminal" | "newWindow" | "openProject" | "find"` ; `Mod` = Cmd sous macOS, Ctrl sinon ; `nextTab` = `Ctrl+Tab` sur les deux plateformes. Le gestionnaire global ignore `save`/`find` (gérés par CodeMirror) quand le focus est dans un éditeur.

- [ ] **Step 1: Tests qui échouent** : `mod_s_is_save_on_both_platforms`, `ctrl_s_is_not_save_on_mac`, `ctrl_tab_is_next_tab_everywhere`, `unknown_combination_is_null`.
- [ ] **Step 2:** échec · **Step 3:** implémenter + brancher · **Step 4:** PASS
- [ ] **Step 5: Commit** `feat(ui): raccourcis de base`

### Task 11: Mesures, liste de vérification, procédure Mac

**Files:** Create: `scripts/perf/{measure-windows.ps1,measure-macos.sh,gen-big-file.mjs,gen-50mb.mjs}` (repris du spike, adaptés à l'app : binaire `absinthe`, dossier de données `dev.coresys.absinthe`, ouverture d'un projet de test via argument), `docs/perf/phase1-windows.md`, `docs/perf/phase1-macos.md` (gabarit), `docs/checklists/phase1.md` ; Modify: `docs/perf/PROCEDURE-macos.md` (section Phase 1), `docs/superpowers/plans/README.md` (statuts)

- [ ] **Step 1:** Rejouer toutes les mesures en release sous Windows, remplir `phase1-windows.md` (mêmes colonnes que la Phase 0).
- [ ] **Step 2:** `docs/checklists/phase1.md` : docking, multi-écrans, projets multiples, conflits de fichiers, fermeture/quitter, terminal, avec la colonne Windows remplie par l'assistant (vérifiable par CDP) et les cases « souris / Mac » à remplir par l'auteur.
- [ ] **Step 3: Commit** `docs(phase1): mesures et liste de verification`
