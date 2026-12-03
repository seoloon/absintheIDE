# Phase 2 — Intelligence (LSP, Rust, TypeScript, Slint, débogage) : plan d'implémentation

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.
>
> **Révisé le 2026-12-02 par l'assistant pendant l'absence de l'auteur** (règle de révision, `README.md`). Conception :
> `docs/superpowers/specs/2026-12-02-phase2-intelligence-design.md` (à valider par l'auteur) ; ADR 0007. Les décisions
> marquées *(choix de l'assistant)* sont à confirmer. Découpage d'exécution proposé : 2a = Tasks 1–2 (cœur Rust pur),
> 2b = Tasks 3–5 (branchement, édition, Problèmes/Sortie/installation), 2c = Tasks 6–8 (Rust/Cargo, web, Slint),
> 2d = Tasks 9–11 (DAP, mesures).

**Goal:** Diagnostics, autocomplétion, survol, signature, navigation, références, renommage, actions de code et formatage via les language servers officiels pour Rust, TypeScript/Next.js, Slint, HTML/CSS/Tailwind, JSON, TOML, ESLint ; intégration Cargo ; débogage Rust et Node via DAP ; tout autre langage déclarable dans `languages.toml`.

**Architecture:** (ADR 0007) Le crate `absinthe-lsp` (sans Tauri) est **le seul client** de chaque language server : un processus par (serveur, racine), démarré à l'ouverture du premier document concerné, supervisé (redémarrage borné, arrêt à l'inactivité, journal). Il **multiplexe** : chaque fenêtre a un `LSPClient` de `@codemirror/lsp-client` par canal, avec un transport Tauri (`lsp_send` → cœur, événement cœur `lspMessage` → fenêtre). Le cœur répond à `initialize` depuis le cache, renumérote les requêtes, ignore les `didOpen`/`didChange`/`didClose` des fenêtres et les envoie lui-même depuis ses documents (versions = versions collab, changements incrémentaux UTF-16 dérivés des `ChangeSet`), remplace une réponse périmée par `ContentModified`, répond aux requêtes du serveur, et applique lui-même les `WorkspaceEdit` (renommage, actions de code). Débogage : crate `absinthe-dap`, même modèle.

**Tech Stack:** Rust 1.100 · tokio (`process`, `io-util`, `time`) · `serde_json` (pas de `lsp-types` : le multiplexeur route du JSON) · `url` (déjà dans l'arbre via Tauri : chemins ↔ URI Windows) · `toml` (déjà dans l'arbre : `languages.toml`) · cadrage `Content-Length` écrit à la main · `@codemirror/lsp-client` 6.3, `@codemirror/lint`, `@codemirror/autocomplete` · serveurs : rust-analyzer, vtsls, vscode-langservers-extracted (HTML, CSS, JSON, ESLint), @tailwindcss/language-server, taplo, slint-lsp · DAP : codelldb, js-debug.

**Spec:** cahier §4 (et §2 pour DAP), §12, §15 ; `docs/superpowers/specs/2026-12-02-phase2-intelligence-design.md`.

## Global Constraints

- Mémoire : sur le Mac 8 Go de référence, IDE + serveurs actifs avec un projet Tauri ouvert (rust-analyzer + vtsls + Tailwind) mesuré et publié dans `docs/perf/phase2-*.md` ; objectif proposé < 2,5 Go *(choix de l'assistant)*. Serveurs démarrés à l'ouverture d'un document de leur langage ; arrêtés après 10 min sans document ouvert *(choix de l'assistant)*.
- **IDE « clé en main »** (décision de l'auteur, 2026-12-03, conception §7) : les serveurs officiels sont livrés dans l'installateur en versions figées (Node + serveurs npm depuis un lockfile, binaires rust-analyzer / taplo / slint-lsp vérifiés par SHA-256) ; onglet « Modules » des Réglages pour les mettre à jour (dans `<données>/servers`, prioritaire) ou revenir à la version livrée. Ce qui touche le système (chaîne Rust, `rust-src`, serveurs déclarés par l'utilisateur) n'est jamais installé sans confirmation : commande exacte affichée, exécutée dans un terminal visible après accord. Les agents n'installent rien en global ni par `cargo install` ; le script de build télécharge dans un dossier ignoré par git.
- « Autres langages » : tout serveur se déclare dans `languages.toml` utilisateur (`<config>/languages.toml`) sans recompiler ; pas de fichier par projet (sécurité).
- Un serveur qui plante après son initialisation est relancé au plus 3 fois en 3 min, puis « En échec » avec un bouton « Redémarrer » et son journal ; un serveur qui ne démarre pas (absent, quitte avant `initialize`) n'est pas relancé.
- Positions LSP en UTF-16 (seul encodage de `@codemirror/lsp-client`) ; URI `file:///D:/…` normalisées (lecteur en majuscule, `%3A` décodé).
- Jamais de verrou `Core` tenu pendant un `await` ni pendant un appel d'API de fenêtre ; les méthodes de `absinthe_lsp::Lsp` sont synchrones et non bloquantes (elles postent un message à la tâche du serveur), sauf `shutdown_all`.
- Commandes Tauri qui touchent disque, processus ou fenêtres : `async`.
- **Interface** : chaque action a une entrée visible (bouton, menu, panneau) et son raccourci dans l'infobulle et dans la liste de « Réglages » (`BINDINGS` de `ui/src/workbench/keymap.ts` reste la source unique) ; raccourcis sûrs sur AZERTY : `KeyboardEvent.code` quand le caractère demande AltGr, ni `Ctrl+.` (Maj sur AZERTY) ni `Ctrl+Alt+…` (= AltGr sous Windows). Raccourcis : complétion `Ctrl+Espace`, correction rapide `Alt+Entrée`, définition `F12` / `Ctrl+clic`, références `Maj+F12`, renommer `F2`, formater `Maj+Alt+F`, signature `Ctrl+Maj+Espace`, build Cargo `Ctrl+F9`, débogage `F5`/`F9`/`F10`/`F11`/`Maj+F11`/`Maj+F5`.
- **Fidélité jet-01** : `docs/design/jet-01/screens/Main.png` (et `.light`) — soulignés ondulés, info-bulle d'erreur (message, `code · source`, liste de corrections avec `Alt ↵`), onglets du bas *Problèmes* (pastilles erreurs/avertissements) / *Cargo* / *Sortie*, barre d'état `✗ n ⚠ m` et `✓ rust-analyzer`, compteurs dans l'explorateur. Méthode de comparaison : `HANDOFF.md` (« Fidélité au design »).
- Hors phase : coloration sémantique (sauf `.slint`, sans grammaire Lezer), serveurs distants (Phase 5), gestion des dépendances (Phase 3), Linux.

## Review Focus

1. **Serveur qui plante en boucle** → arrêt après 3 relances et message clair. → test `supervisor::supervisor_gives_up_after_three_crashes` (Task 2).
2. **Requête arrivée pendant que le document change** → la fenêtre reçoit `ContentModified`, pas de complétion au mauvais endroit. → test `mux::stale_response_is_dropped` (Task 1).
3. **Deux fenêtres demandent un survol en même temps** → chacune reçoit sa propre réponse. → test `mux::ids_are_remapped_per_client` (Task 1).
4. **Fichier hors de tout projet ou sans marqueur** → pas de serveur démarré à la racine du disque. → test `root::root_detection_requires_marker` (Task 2).
5. **Monorepo** (plusieurs `Cargo.toml` / `package.json`) → un serveur par racine de workspace, pas un par crate. → test `root::root_detection_picks_nearest_workspace_root` (Task 2).
6. **Renommage multi-fichiers** → tous les fichiers modifiés, ou aucun si une version ne correspond plus. → test `edit::workspace_edit_with_stale_version_is_refused` (Task 4).
7. **Fenêtre fermée pendant une requête / débogage** → le serveur et la session survivent. → tests `mux::client_gone_cancels_its_requests` (Task 1), `dap::session_survives_window_close` (Task 9).

---

### Task 1: Multiplexeur LSP (crate `absinthe-lsp`) — 2a

**Files:**
- Create: `crates/lsp/{Cargo.toml,src/lib.rs,src/framing.rs,src/uri.rs,src/text.rs,src/mux.rs}`
- Modify: `Cargo.toml` (membre `crates/lsp`), `crates/core/src/changeset.rs` (`apply_with`)

**Interfaces:**
- `absinthe_core::changeset::apply_with(rope: &mut Rope, changes: &Value, on_replace: impl FnMut(&Rope, usize, usize, &str)) -> Result<(), ChangeError>` : comme `apply`, appelle `on_replace(rope_avant, début_utf16, fin_utf16, texte)` avant chaque remplacement ; `apply` délègue.
- `framing` : `read_message(&mut impl AsyncBufRead + Unpin) -> io::Result<Option<Value>>` (`None` = fin du flux entre deux messages), `write_message(&mut impl AsyncWrite + Unpin, &Value) -> io::Result<()>`, `MAX_MESSAGE = 64 Mio`.
- `uri` : `path_to_uri(&Path) -> String`, `uri_to_path(&str) -> Option<PathBuf>`, `normalize_uri(&str) -> String`.
- `text` : `content_changes(rope: &mut Rope, changes: &Value) -> Result<Vec<Value>, ChangeError>` (applique et renvoie les `TextDocumentContentChangeEvent` successifs, positions UTF-16).
- `mux` :
```rust
pub type ClientId = absinthe_core::ids::WindowId;
pub enum Route { Server(Value), Client(ClientId, Value), AllClients(Value), Log(String) }
pub struct MuxConfig { pub root: PathBuf, pub init_options: Value, pub settings: Value }
impl Mux {
  pub fn new(cfg: MuxConfig) -> Self;
  pub fn start(&mut self) -> Vec<Route>;        // (re)lancement : erreurs aux requêtes en cours + `initialize` du cœur
  pub fn abort(&mut self) -> Vec<Route>;        // échec définitif : erreurs à tout ce qui attend
  pub fn client_message(&mut self, client: &ClientId, msg: Value) -> Vec<Route>;
  pub fn server_message(&mut self, msg: Value) -> Vec<Route>;
  pub fn did_open(&mut self, uri: &str, language_id: &str, version: u64, text: Rope) -> Vec<Route>;
  pub fn did_change(&mut self, uri: &str, version: u64, changes: &[Value], after: &Rope) -> Vec<Route>;
  pub fn did_save(&mut self, uri: &str) -> Vec<Route>;
  pub fn did_close(&mut self, uri: &str) -> Vec<Route>;
  pub fn client_gone(&mut self, client: &ClientId) -> Vec<Route>;
  pub fn is_initialized(&self) -> bool;
  pub fn open_documents(&self) -> usize;
}
```
  Règles : documents gardés (texte + version) et renvoyés en `didOpen` à chaque initialisation ; avant l'initialisation, aucun message de document n'est envoyé ; `initialize` d'une fenêtre attend la réponse du serveur puis reçoit les capacités en cache ; `initialized`, `shutdown` (répondu `null`), `exit`, `textDocument/did*`/`willSave*` des fenêtres ignorés ; `$/cancelRequest` renuméroté ; diagnostics de version antérieure écartés, sinon version retirée et URI normalisée, diffusés ; `window/logMessage` → `Log` ; requêtes du serveur répondues par le cœur (`workspace/configuration` depuis `settings` par section pointée, `window/workDoneProgress/create`, `client/(un)registerCapability`, `workspace/workspaceFolders`, `window/showMessageRequest` → `null`, `workspace/applyEdit` → `{applied:false}` jusqu'à la Task 4, autre → `MethodNotFound`). Capacités client annoncées par le cœur : celles de `@codemirror/lsp-client` + `publishDiagnostics.versionSupport`, `synchronization.didSave`, `codeAction` (littéraux, `resolveSupport.edit`), `inlayHint`, `workspace.{configuration, workspaceFolders, applyEdit, workspaceEdit.documentChanges}`, `window.workDoneProgress`, `general.positionEncodings = ["utf-16"]`, `experimental.serverStatusNotification`.

- [ ] **Step 1 (core):** tests `changeset::apply_with_reports_each_replacement_on_the_current_text` → échoue ; écrire `apply_with`, `apply` délègue ; tous les tests `changeset::*` passent.
- [ ] **Step 2 (framing):** tests `framing::roundtrip_several_messages`, `framing::header_case_and_content_type_are_accepted`, `framing::eof_between_messages_is_none`, `framing::missing_content_length_is_an_error`, `framing::oversized_message_is_refused` → échouent ; écrire le module ; passent.
- [ ] **Step 3 (uri):** tests `uri::path_roundtrip_with_spaces_and_unicode`, `uri::lowercase_drive_and_encoded_colon_are_normalized` (Windows), `uri::non_file_uri_is_kept` → code → passent.
- [ ] **Step 4 (text):** tests `text::insert_and_delete_become_lsp_ranges`, `text::positions_are_utf16`, `text::multi_section_changes_are_sequential` → code → passent.
- [ ] **Step 5 (mux, Review Focus):** tests `mux::ids_are_remapped_per_client`, `mux::client_didopen_is_swallowed`, `mux::diagnostics_broadcast_to_all_clients`, `mux::stale_response_is_dropped`, `mux::initialize_answered_from_cache_for_second_client`, `mux::documents_are_replayed_after_initialize`, `mux::full_sync_server_gets_whole_text`, `mux::server_requests_are_answered_by_core`, `mux::client_gone_cancels_its_requests`, `mux::pending_requests_fail_when_server_restarts` → échouent ; écrire `Mux` ; passent.
- [ ] **Step 6: Vérifier** `cargo test --workspace`, `cargo clippy --workspace -- -D warnings`, `pnpm -C ui typecheck`, `pnpm -C ui test`.
- [ ] **Step 7: Commit** `feat(lsp): multiplexeur lsp (cadrage, uri, changements utf-16, routage)`

### Task 2: Registre de langages et superviseur de serveurs — 2a

**Files:**
- Create: `crates/lsp/src/{config.rs,languages.toml,root.rs,process.rs,supervisor.rs}`, `crates/lsp/tests/rust_analyzer.rs`
- Modify: `crates/core/src/events.rs` (`LspMessage`, `LspStatus`, `LspState`), `crates/lsp/src/lib.rs`

**Interfaces:**
- `config` : `Registry::load(user: Option<&str>) -> (Registry, Option<String>)` (défauts embarqués + fichier utilisateur ; même `id` remplace, `enabled = false` désactive ; erreur → défauts + message) ; `language_of(&Path) -> Option<&str>` ; `servers_for(&Path) -> Vec<&ServerConfig>` (ordre du fichier) ; `server(id)`. `ServerConfig { id, command, args, languages, root_markers: Vec<Marker>, workspace_markers: Vec<Marker>, install: Option<String>, init_options: Value, settings: Value, enabled }`, `Marker { file, contains: Option<String> }` (écrit `"Cargo.toml"` ou `{ file, contains }`).
- `root` : `async fn find_root(fs: &dyn Fs, workspace: &Path, file: &Path, server: &ServerConfig) -> Option<PathBuf>` — jamais hors de `workspace` ; plus proche dossier avec un `root_markers` (liste vide → `workspace`) ; puis plus haut dossier entre celui-ci et `workspace` avec un `workspace_markers`. Lit par le trait `Fs`.
- `process` : `Launcher` (`fn launch(&self, command: &str, args: &[String], cwd: &Path) -> io::Result<Process>`), `Process { stdin, stdout, stderr, guard }` (fin = fin de `stdout` ; arrêt forcé = libérer `guard`), `LocalLauncher` (tokio, `kill_on_drop`, `CREATE_NO_WINDOW`).
- `supervisor` :
```rust
pub struct ServerKey { pub server: String, pub root: PathBuf }   // Display/FromStr : "id@racine"
pub const IDLE: Duration /*10 min*/; pub const RESTART_WINDOW: Duration /*3 min*/; pub const MAX_RESTARTS: usize /*3*/;  // + BACKOFF 1 s, GRACE 2 s
impl Lsp {
  pub fn new(registry: Registry, fs: Arc<dyn Fs>, sink: Arc<dyn EventSink>, launcher: Arc<dyn Launcher>) -> Self;
  pub fn registry(&self) -> &Registry;
  pub async fn servers_for(&self, workspace: &Path, file: &Path) -> Vec<ServerKey>;
  pub fn open(&self, key: &ServerKey, path: &Path, version: u64, text: Rope);   // démarre si besoin
  pub fn change(&self, key: &ServerKey, path: &Path, version: u64, changes: Vec<Value>, after: Rope);
  pub fn save(&self, key: &ServerKey, path: &Path);
  pub fn close(&self, key: &ServerKey, path: &Path);
  pub fn client_message(&self, key: &ServerKey, client: &WindowId, msg: Value);
  pub fn client_gone(&self, client: &WindowId);
  pub fn restart(&self, key: &ServerKey);
  pub fn state(&self, key: &ServerKey) -> Option<LspState>;
  pub fn log(&self, key: &ServerKey) -> String;     // tampon circulaire 256 Kio : stderr + logMessage
  pub async fn shutdown_all(&self);
}
```
  Événements : `CoreEvent::LspMessage { server: String, message: Value }` → `to_window(client)` ; `CoreEvent::LspStatus { server: String, state: LspState }` → `to_all` ; `LspState = Starting | Running | Restarting { attempt } | Failed { message, install } | Stopped` (`#[serde(tag = "kind")]`).
- Défauts `languages.toml` : rust-analyzer ; vtsls (`--stdio`, `vtsls.autoUseWorkspaceTsdk = true`) ; ESLint (marqueurs : fichiers de configuration ESLint) ; HTML, CSS, JSON (`vscode-*-language-server --stdio`, racine = projet) ; Tailwind (`package.json` contenant `"tailwindcss"`) ; taplo (`lsp stdio`) ; slint-lsp. Langages : rust, typescript, typescriptreact, javascript, javascriptreact, json, css, scss, html, toml, slint.

- [ ] **Step 1 (config):** tests `config::defaults_parse_and_cover_priority_languages`, `config::user_file_overrides_and_adds_servers`, `config::invalid_user_file_keeps_defaults` → code + `languages.toml` → passent.
- [ ] **Step 2 (root, Review Focus):** tests `root::root_detection_requires_marker`, `root::root_detection_picks_nearest_workspace_root`, `root::marker_content_is_checked`, `root::empty_markers_mean_project_root` → code → passent.
- [ ] **Step 3 (events):** variantes `LspMessage`/`LspStatus` dans `CoreEvent` (sérialisation vérifiée par `events::lsp_status_serializes_with_kind`).
- [ ] **Step 4 (supervisor, Review Focus):** lanceur factice en mémoire (`tokio::io::duplex`, serveur LSP minimal scriptable) ; tests `supervisor::client_messages_reach_server_and_back`, `supervisor::supervisor_gives_up_after_three_crashes`, `supervisor::restart_replays_open_documents`, `supervisor::idle_server_is_stopped`, `supervisor::missing_server_reports_install_command`, `supervisor::server_that_exits_before_initialize_is_not_restarted` (temps tokio en pause) → échouent ; écrire `process.rs` et `supervisor.rs` (une tâche tokio par serveur, canal de commandes non borné, tâche de lecture stdout, tâche stderr → journal) ; passent.
- [ ] **Step 5 (serveur réel):** `tests/rust_analyzer.rs::rust_analyzer_publishes_diagnostics_and_answers_hover` (`#[ignore]`, binaire dans `ABSINTHE_TEST_RUST_ANALYZER`, défaut `rust-analyzer`) : petit projet Cargo temporaire avec une erreur de type, `open`, `initialize` d'une fenêtre, diagnostics reçus, survol répondu. Lancer : `ABSINTHE_TEST_RUST_ANALYZER=<binaire> cargo test -p absinthe-lsp --test rust_analyzer -- --ignored`.
- [ ] **Step 6: Vérifier** (les 4 commandes) ; **Commit** `feat(lsp): registre languages.toml, racines et superviseur de serveurs`

> **Fait en 2a (à savoir pour la suite) :** `Lsp::open` démarre la tâche du serveur avec `tokio::spawn` : l'appeler
> depuis une commande Tauri `async` ou une tâche tokio (pas depuis `setup` ni un gestionnaire d'événement de fenêtre) ;
> les autres méthodes ne font que poster et s'appellent de partout. `Mux::is_initializing()` existe (échec d'`initialize`).
> Le `rust-analyzer` du `PATH` de la machine de l'assistant est le proxy rustup sans composant : il échoue au démarrage
> (« Unknown binary ») → état `Failed` avec la commande d'installation, comme prévu ; le vrai binaire est celui de
> l'extension VS Code (`~/.vscode/extensions/rust-lang.rust-analyzer-*/server/rust-analyzer.exe`). Test réel :
> diagnostic `rustc` « mismatched types » et survol `let x: i32` reçus en 18 s.

### Task 3: Branchement cœur ↔ Tauri ↔ éditeur (diagnostics, complétion, survol, signature, définition, références, formatage) — 2b

**Files:**
- Create: `src-tauri/src/lsp.rs`, `ui/src/lsp/{transport.ts,sendQueue.ts,sendQueue.test.ts,workspace.ts,clients.ts,diagnostics.ts,diagnostics.test.ts,extensions.ts}`
- Modify: `src-tauri/Cargo.toml` (`absinthe-lsp`), `src-tauri/src/{state.rs,documents.rs,lib.rs,projects.rs,quit.rs,windows.rs}`, `crates/core/src/document.rs` (`rope()`), `crates/core/src/events.rs` (`Diagnostics`), `crates/lsp/src/supervisor.rs` (`stop_under`, magasin de diagnostics), `ui/package.json` (`@codemirror/lsp-client`, `@codemirror/lint`, `@codemirror/autocomplete`), `ui/src/editor/{EditorPanel.tsx,collab.ts}`, `ui/src/lib/core.ts`, `ui/src/workbench/keymap.ts`

**Interfaces:**
- `Core.lsp: absinthe_lsp::Lsp` (registre : défauts + `<config>/languages.toml` lu par `Fs` ; erreur → `LspStatus`/Sortie) ; `Core.doc_servers: Mutex<HashMap<(WorkspaceId, DocId), Vec<ServerKey>>>`.
- `open_document` renvoie `{ ...DocSnapshot, lsp: Option<String> }` (canal = premier serveur ; agrégé en Task 7).
- Commande `lsp_send(window: WindowId, server: String, message: String)` (async).
- Synchronisation : helper `lsp_sync(core, ws, doc, since)` = `Document::pull(since)` → `lsp.change(...)` ; appelé après `push_updates` accepté, rechargement disque, `resolve_conflict`, `save_document` (`Reloaded`) ; `lsp.save` après `mark_saved` ; `lsp.close` à la fermeture du document ; `lsp.client_gone(window)` à la destruction d'une fenêtre ; `lsp.stop_under(root)` à la fermeture d'un projet ; `lsp.shutdown_all().await` avant de quitter. Aucun verrou `Core` tenu pendant ces appels inutilement (ils ne bloquent pas, mais sortir les données avant).
- Diagnostics : le superviseur intercepte `publishDiagnostics` (au lieu de le diffuser aux clients), garde la dernière liste par (serveur, URI) et émet `CoreEvent::Diagnostics { server, uri, diagnostics }` à toutes les fenêtres ; commande `lsp_diagnostics()` pour l'état initial. Test `supervisor::diagnostics_are_stored_and_emitted`.
- UI : `transport.ts` (`Transport` sur `lsp_send` + `onCore("lspMessage")`) ; `sendQueue.ts` : envois sérialisés, chaque **requête** attend `flushAll()` des `coreCollab` de la fenêtre (ordre `didChange` → requête) ; `workspace.ts` `CoreWorkspace extends Workspace` : n'envoie ni `didOpen` ni `didClose`, plusieurs vues par URI (vue principale = la première), `syncFiles` comme `DefaultWorkspace` (les `didChange` produits sont ignorés par le cœur mais tiennent les correspondances de positions), `displayFile` → `open_file` ; `clients.ts` : un `LSPClient` par (fenêtre, canal), `rootUri` inutile (le cœur l'a), `timeout` 10 s ; `diagnostics.ts` : extension par vue alimentée par `Diagnostics` (pas `serverDiagnostics` de la bibliothèque, qui n'affiche qu'une vue par fichier), conversion `fromPositionChecked` UTF-16 bornée ; `extensions.ts` : `serverCompletion`, `hoverTooltips`, `signatureHelp`, définition/références/formatage avec les raccourcis de `BINDINGS`.
- Raccourcis ajoutés à `BINDINGS` (portée éditeur) : `completion` Ctrl+Espace, `signature` Ctrl+Maj+Espace, `definition` F12, `references` Maj+F12, `format` Maj+Alt+F ; menu contextuel de l'éditeur **et** menu « … » du groupe : « Aller à la définition », « Rechercher les références », « Formater le document », chacun avec son raccourci affiché.

- [ ] **Step 1:** test TS `sendQueue::requests_wait_for_flush_and_keep_order`, `diagnostics::positions_are_clamped_utf16` → échouent → code → passent.
- [ ] **Step 2:** test Rust `supervisor::diagnostics_are_stored_and_emitted`, `supervisor::stop_under_root_stops_its_servers` → code → passent.
- [ ] **Step 3:** glue `src-tauri` (commandes, hooks documents/fenêtres/projets/quitter), `open_document` avec canal.
- [ ] **Step 4:** UI : transport, `CoreWorkspace`, clients, extensions, diagnostics, raccourcis, entrées de menu.
- [ ] **Step 5: Vérifier** sur l'app réelle (pilote CDP, `HANDOFF.md`), avec `PATH` préfixé par le dossier `server` de l'extension VS Code rust-analyzer : projet AbsintheIDE ouvert, `crates/core/src/app.rs` → erreur volontaire soulignée (puis retirée), complétion après `self.`, survol avec documentation, F12 ouvre la définition dans un autre fichier, Maj+F12 liste les références, Maj+Alt+F formate ; même fichier dans deux fenêtres : un seul processus rust-analyzer (`Get-Process`), diagnostics dans les deux ; capture 1440×900 comparée à `Main.png` (souligné, info-bulle).
- [ ] **Step 6:** les 4 commandes ; **Commit** `feat(lsp): branchement editeur (diagnostics, completion, survol, navigation, formatage)`

### Task 4: Modifications par le cœur : renommage, actions de code, `applyEdit`, indices en ligne — 2b

**Files:**
- Create: `crates/lsp/src/edit.rs`, `ui/src/lsp/{rename.ts,codeActions.tsx,inlayHints.ts}`
- Modify: `crates/lsp/src/{mux.rs,supervisor.rs}` (`EditHandler`), `src-tauri/src/{lsp.rs,documents.rs}`, `ui/src/editor/EditorPanel.tsx`, `ui/src/workbench/keymap.ts`, `ui/src/settings/SettingsForm.tsx`

**Interfaces:**
- `edit::text_edits_to_changeset(rope: &Rope, edits: &[Value]) -> Result<Value, EditError>` (TextEdit UTF-16 → `ChangeSet` CodeMirror JSON, tri, chevauchement refusé) ; `edit::plan_workspace_edit(edit: &Value, versions: impl Fn(&str) -> Option<u64>) -> Result<Vec<(String uri, Vec<Value> edits)>, EditError>` (`changes` et `documentChanges` ; version différente → tout refusé ; créations/renommages de fichiers refusés : non annoncés).
- `src-tauri` : `apply_workspace_edit(core, ws, edit) -> Result<Summary, String>` : documents ouverts → mise à jour collab du client `"lsp"` (diffusée comme une frappe, `DocChanged`) ; fichiers non ouverts → ouverts en document, modifiés, **enregistrés** (l'utilisateur a confirmé l'aperçu) ; tout ou rien (validation avant écriture).
- `pub trait EditHandler: Send + Sync { fn apply(&self, edit: Value) -> BoxFuture<'static, bool> }` passé à `Lsp::new` ; le `Mux` renvoie `Route::ApplyEdit { id, edit }` pour `workspace/applyEdit`, le superviseur répond `{applied}`.
- Commande `lsp_apply_edit(window, edit)` pour le renommage et les actions de code.
- UI : renommer (`F2`, menu contextuel « Renommer… ») : `prepareRename` si annoncé, boîte de dialogue cscl-ui, puis **aperçu** « n modifications dans m fichiers » + confirmation, puis `lsp_apply_edit` ; actions de code (`Alt+Entrée`, ampoule dans l'info-bulle de diagnostic et dans la marge, menu contextuel « Afficher les corrections ») : `textDocument/codeAction` sur la sélection avec les diagnostics qui la couvrent, liste comme la maquette (icône ampoule, `Alt ↵` sur la première), `edit` → `lsp_apply_edit`, `command` → `workspace/executeCommand`, sinon `codeAction/resolve` ; indices en ligne (`textDocument/inlayHint` sur la zone visible, après 300 ms sans frappe, `workspace/inlayHint/refresh`), réglage « Indices en ligne » (Réglages, par défaut actif).

- [ ] **Step 1:** tests `edit::text_edits_become_one_changeset`, `edit::overlapping_edits_are_refused`, `edit::workspace_edit_with_stale_version_is_refused`, `edit::changes_and_document_changes_are_both_read`, `mux::apply_edit_request_is_routed_to_core` → code → passent.
- [ ] **Step 2:** glue `src-tauri` + test `supervisor::apply_edit_answer_reaches_server`.
- [ ] **Step 3:** UI renommage, actions de code, indices en ligne, réglage, raccourcis (`rename` F2, `quickFix` Alt+Entrée) dans `BINDINGS`.
- [ ] **Step 4: Vérifier** (app réelle, rust-analyzer) : renommer une fonction de `absinthe-core` utilisée dans `src-tauri` modifie les deux crates (fichiers non ouverts compris), `cargo check` passe ; « Importer `std::path::PathBuf` » par `Alt+Entrée` (scénario de la maquette) ; indices de type visibles ; comparaison avec `Main.png`.
- [ ] **Step 5:** les 4 commandes ; **Commit** `feat(lsp): renommage, actions de code et indices en ligne appliques par le coeur`

### Task 5: Problèmes, Sortie, état des serveurs, installation confirmée — 2b

**Files:**
- Create: `ui/src/lsp/{ProblemsPanel.tsx,OutputPanel.tsx,ServerStatus.tsx,problems.ts,problems.test.ts,InstallPrompt.tsx}`
- Modify: `crates/lsp/src/supervisor.rs` (progression, `CoreEvent::LspLog`), `crates/core/src/{events.rs,registry.rs}` (types de panneau `problems`, `output`), `src-tauri/src/{lsp.rs,terminals.rs}`, `ui/src/workbench/{StatusBar.tsx,Workbench.tsx}`, `ui/src/files/FileTree.tsx`, `ui/src/workbench/keymap.ts`

**Interfaces:**
- Panneaux `problems` (liste par fichier, filtres Erreurs / Avertissements / Infos et texte, clic → ouvre à la position, compteurs dans l'onglet comme la maquette) et `output` (sélecteur de serveur, journal `lsp_log(server)` + `CoreEvent::LspLog { server, text }` regroupé toutes les 200 ms, bouton « Redémarrer »).
- `LspState` gagne `busy: bool` pour `Running` (`$/progress` begin/end, `experimental/serverStatus.quiescent`) ; barre d'état : `✗ n ⚠ m` (bouton → Problèmes, raccourci `problems` Ctrl+Maj+M) et un élément par serveur actif (`✓ rust-analyzer`, indicateur d'activité, `✗` en échec → Sortie) ; explorateur : compteur d'erreurs par fichier et dossier (couleur maquette).
- Installation : un serveur `Failed { install: Some(cmd) }` affiche une bannière dans l'éditeur concerné (« rust-analyzer n'est pas installé » + commande exacte + « Installer… ») ; `ConfirmDialog` répète la commande ; après accord, un panneau terminal s'ouvre à la racine du projet et la commande y est tapée (visible) ; `{servers}` remplacé par `<données>/servers` ; bouton « Réessayer » → `lsp.restart`. Commande `lsp_install(window, server)`.

- [ ] **Step 1:** tests `problems::groups_and_filters_by_severity` (TS), `supervisor::progress_marks_server_busy`, `supervisor::log_events_are_batched` → code → passent.
- [ ] **Step 2:** panneaux, barre d'état, explorateur, installation.
- [ ] **Step 3: Vérifier** : Problèmes avec erreurs d'un fichier non ouvert (vérification `cargo check` de rust-analyzer) ; serveur absent (`languages.toml` utilisateur pointant vers une commande inexistante, dans un dossier de config de test) → bannière, confirmation, commande visible dans un terminal ; `rust-analyzer` arrêté de force 4 fois → « En échec » + Redémarrer ; capture comparée à `Main.png` (onglets du bas, barre d'état).
- [ ] **Step 4:** les 4 commandes ; **Commit** `feat(lsp): problemes, sortie, etat des serveurs et installation confirmee`

### Task 5b: Serveurs livrés avec l'IDE et onglet « Modules » — 2b

Ajoutée le 2026-12-03 (décision de l'auteur : IDE clé en main ; conception §7).

**Files:**
- Create: `servers/package.json` + `servers/package-lock.json` (serveurs npm figés), `servers/manifest.toml` (Node et binaires : version, URL par plateforme, SHA-256, licence), `scripts/fetch-servers.mjs` (télécharge, vérifie, installe dans `src-tauri/resources/servers/<plateforme>/`, ignoré par git ; lancé par `beforeDevCommand`/`beforeBuildCommand` s'il manque quelque chose), `crates/lsp/src/resolve.rs`, `ui/src/settings/ModulesPanel.tsx`, `THIRD_PARTY_LICENSES.md` (généré)
- Modify: `crates/lsp/src/{languages.toml,config.rs,supervisor.rs}`, `src-tauri/{tauri.conf.json,src/lsp.rs}`, `ui/src/settings/SettingsPanel.tsx`, `.gitignore`

**Interfaces:**
- `resolve::command(server, cfg, dirs) -> Resolved { program, args, source: Source }` avec `Source = User | Updated | Bundled | System` ; ordre : `languages.toml` utilisateur → `<données>/servers` → ressources de l'app → `PATH`. Les serveurs npm se lancent avec le Node livré (`node <entrée du paquet>`), jamais celui du système.
- Défauts de `languages.toml` : plus de commande `install` pour les serveurs livrés ; `rust-analyzer` garde un contrôle de la chaîne Rust : `cargo`/`rustc` absents → bannière « La chaîne Rust n'est pas installée » (commande rustup-init officielle, confirmation, terminal visible) ; sysroot sans `lib/rustlib/src` → bannière `rustup component add rust-src`.
- Onglet « Modules » des Réglages : une ligne par serveur (nom, version, provenance, état du superviseur, taille), boutons « Mettre à jour » (dernière version : npm via le Node livré dans `<données>/servers` ; binaires depuis la page de publication officielle, empreinte vérifiée quand l'éditeur en publie une) et « Revenir à la version livrée » ; commande `lsp_modules()` / `lsp_update_module(id)` / `lsp_reset_module(id)` ; relance du serveur après changement.
- Tasks 7 et 8 utilisent ces serveurs livrés (plus de `ABSINTHE_SERVERS_DIR` scratchpad) ; slint-lsp devient vérifiable sur cette machine.

- [ ] **Step 1:** tests `resolve::user_config_wins`, `resolve::updated_beats_bundled`, `resolve::falls_back_to_path`, `resolve::npm_server_runs_with_bundled_node` ; test du script : empreinte fausse → échec sans rien installer → code → passent.
- [ ] **Step 2:** manifeste + lockfile (versions actuelles), script de téléchargement, ressources Tauri, onglet Modules, bannières chaîne Rust / `rust-src`.
- [ ] **Step 3: Vérifier** : `pnpm tauri build --no-bundle` puis le bundle NSIS → taille de l'installateur relevée dans `docs/perf/` (objectif ≈ +55 Mo) ; sur une session sans Node ni rust-analyzer dans le `PATH`, ouvrir un `.json`, un `.rs`, un `.toml` → diagnostics et survol ; « Mettre à jour » puis « Revenir à la version livrée » sur vscode-langservers-extracted ; capture de l'onglet Modules (clair, sombre).
- [ ] **Step 4:** les 4 commandes ; **Commit** `feat(lsp): serveurs livres avec l'ide et onglet modules`

### Task 5c: Menus contextuels de l'IDE et copie des diagnostics — 2b

Ajoutée le 2026-12-03 (demande de l'auteur : « retirer le menu clic droit du navigateur par défaut, ajouter un maximum
de menus clic droit customisés pertinents avec de vraies fonctionnalités » ; « les warn et danger… on peut copier les
résultats »).

**Files:**
- Create: `ui/src/lib/textMenu.ts` (menu des champs de saisie), `ui/src/lsp/diagnosticText.ts` + `diagnosticText.test.ts`
- Modify: `ui/src/main.tsx` (ou point d'entrée équivalent), `ui/src/editor/EditorPanel.tsx`, `ui/src/dock/Tab.tsx`, `ui/src/files/FileTree.tsx`, `ui/src/terminal/*`, `ui/src/lsp/{ProblemsPanel.tsx,OutputPanel.tsx,ServerStatus.tsx,codeActions.tsx}`, `ui/src/settings/ModulesPanel.tsx`, `ui/src/workbench/StatusBar.tsx`, `src-tauri` si une commande manque (ex. « Afficher dans l'Explorateur »)

**Interfaces:**
- Le menu natif du navigateur n'apparaît **nulle part** (écouteur `contextmenu` global, `preventDefault`) ; les champs de saisie et zones de texte reçoivent le menu `textMenu` (Couper, Copier, Coller, Tout sélectionner). Presse-papiers : `navigator.clipboard` si WebView2 le permet sans invite, sinon `tauri-plugin-clipboard-manager`.
- Menus cscl-ui (`useContextMenu`, comme `Tab.tsx` / `FileTree.tsx`), libellés en français avec le raccourci entre parenthèses quand il existe (`BINDINGS` reste la source unique). Chaque entrée fait une vraie action ; aucune entrée « à venir ». Inventaire minimal :
  - **Éditeur** : Couper / Copier / Coller, Tout sélectionner, Commenter la ligne, actions LSP existantes, Copier le chemin, Copier le chemin relatif, Copier `chemin:ligne`, Afficher dans l'explorateur de l'IDE, Afficher dans l'Explorateur Windows / le Finder.
  - **Onglets** : existants + Copier le chemin, Afficher dans l'explorateur de l'IDE, Fermer les autres / à droite / tout (si absents).
  - **Explorateur** : existants + Copier le chemin / chemin relatif, Afficher dans l'Explorateur Windows / le Finder, Ouvrir un terminal ici.
  - **Terminal** : Copier, Coller, Tout sélectionner, Effacer, Nouveau terminal, Fermer.
  - **Problèmes** : sur une ligne : Aller à, Copier le message, Copier avec l'emplacement, Copier les problèmes du fichier, Copier tous les problèmes (filtres appliqués), Afficher les corrections ; sur un fichier : Copier ses problèmes, Ouvrir.
  - **Carte d'erreur / survol** : bouton « Copier » visible (icône, infobulle) en plus du menu.
  - **Sortie** : Copier la sélection, Copier tout le journal, Effacer l'affichage, Redémarrer le serveur.
  - **Barre d'état** (élément serveur) : Redémarrer, Afficher la sortie ; (compteurs) Afficher les problèmes.
  - **Modules** : Mettre à jour, Revenir à la version livrée, Ouvrir le dossier du module.
- Format de copie d'un diagnostic, unique et réutilisé par la Phase 4 (envoi à l'agent) : `diagnosticText(d, root)` → `chemin/relatif.rs:12:5: erreur[E0308] (rustc) message` ; plusieurs diagnostics = une ligne chacun, triés par fichier puis position ; option « avec le code » ajoutant la ligne de code concernée.

- [ ] **Step 1:** test `diagnosticText::formats_and_sorts` (sévérités en français, code et source optionnels, chemin relatif, tri) → code → passe.
- [ ] **Step 2:** écouteur global, `textMenu`, menus listés ci-dessus.
- [ ] **Step 3: Vérifier** dans l'instance isolée : clic droit (CDP `rclick`) sur chaque zone → menu cscl-ui, jamais le menu natif ; chaque entrée exécutée une fois (presse-papiers relu) ; captures clair/sombre de deux menus.
- [ ] **Step 4:** les 4 commandes ; **Commit** `feat(ui): menus contextuels de l'ide et copie des diagnostics`

### Task 6: Rust et Cargo — 2c

**Files:**
- Create: `crates/lsp/src/cargo.rs`, `crates/lsp/tests/fixtures/cargo-check.jsonl`, `src-tauri/src/cargo.rs`, `ui/src/lsp/{CargoPanel.tsx,runnables.ts}`
- Modify: `crates/lsp/src/supervisor.rs` (`set_settings` → `workspace/didChangeConfiguration`), `ui/src/settings/SettingsForm.tsx`, `ui/src/workbench/keymap.ts`

**Interfaces:**
- `cargo::parse_line(line: &str) -> Option<CargoMessage>` (`compiler-message` → diagnostics LSP par fichier ; `rendered` gardé pour l'affichage). **Attention :** `column_start` de rustc compte des caractères Unicode, pas des unités UTF-16 : convertir avec le texte du fichier (`Fs`).
- `build`/`check`/`clippy` : processus du cœur (tubes, pas de PTY) avec `--message-format=json-diagnostic-rendered-ansi` ; `rendered` → panneau « Cargo » (xterm en lecture seule, comme la maquette) ; diagnostics → Problèmes (source `cargo`, remplacés à chaque exécution). `run`/`test`/`bench`/`fmt` : dans un terminal (PTY), sortie normale. Boutons de la barre du panneau Cargo (Build `Ctrl+F9`, Clippy, Test, Fmt, Arrêter) avec raccourcis dans les infobulles.
- Clippy comme vérification de rust-analyzer : réglage « Vérifier avec Clippy » → `Lsp::set_settings("rust-analyzer", …check.command = "clippy")`.
- « Exécuter / Tester » : `experimental/runnables` de rust-analyzer → icônes ▶ dans la marge des `fn main` et `#[test]` (menu : Exécuter, Tester, Déboguer en Task 10), commande lancée dans un terminal.

- [ ] **Step 1:** capturer une sortie réelle (`cargo check --message-format=json` sur un projet temporaire avec une erreur et un caractère non ASCII avant l'erreur) dans la fixture ; tests `cargo::parses_compiler_message`, `cargo::columns_are_converted_to_utf16`, `supervisor::settings_change_notifies_server` → code → passent.
- [ ] **Step 2:** panneau Cargo, tâches, runnables, réglage Clippy.
- [ ] **Step 3: Vérifier** sur AbsintheIDE : Build → erreurs dans Problèmes et rendu coloré dans Cargo ; ▶ sur un `#[test]` du cœur → test lancé ; capture comparée à `Main.png`.
- [ ] **Step 4:** les 4 commandes ; **Commit** `feat(cargo): taches cargo, diagnostics et runnables`

### Task 7: TypeScript, Next.js, Tailwind, ESLint, Prettier ; canaux multi-serveurs — 2c

**Files:**
- Create: `crates/lsp/src/channel.rs`, `crates/core/src/next_routes.rs` (à déplacer vers `crates/project` en Phase 3), `ui/src/lsp/RoutesPanel.tsx`
- Modify: `crates/lsp/src/{supervisor.rs,languages.toml}`, `src-tauri/src/{lsp.rs,documents.rs}`

**Interfaces:**
- **Canal** (une vue = un client, vérifié dans `@codemirror/lsp-client`) : `Channel` agrège les serveurs d'un fichier (ordre de `languages.toml`) : `initialize` = capacités fusionnées (fournisseurs OU, caractères déclencheurs unis) ; `completion` et `codeAction` envoyés à tous les serveurs capables, résultats concaténés (`isIncomplete` OU), éléments marqués de leur serveur d'origine (`data` enveloppé) pour `completionItem/resolve` et `codeAction/resolve` ; autres requêtes → premier serveur capable ; attente bornée à 2 s par serveur (résultats partiels). `open_document` renvoie l'identifiant du canal ; `lsp_send` route vers le canal.
- vtsls : `vtsls.autoUseWorkspaceTsdk` (TypeScript du projet) ; ESLint : réglages complets attendus par `vscode-eslint-language-server` (`validate`, `workingDirectory`, `experimental.useFlatConfig`, `problems`, `codeActionOnSave`, `nodePath` — reprendre ceux de nvim-lspconfig) ; Prettier : si une configuration Prettier existe, « Formater » utilise `node <projet>/node_modules/prettier/bin/prettier.cjs --stdin-filepath <fichier>` (lancé par le cœur, résultat appliqué en diff collab) au lieu du serveur ; réglage « Formater à l'enregistrement » par langage.
- Lancement des serveurs npm : `node <données>/servers/node_modules/<paquet>/<bin>` (lu dans `package.json` du paquet) — Windows ne lance pas les `.cmd`. Variable de développement `ABSINTHE_SERVERS_DIR` pour pointer un dossier de test.
- Routes Next.js : `next_routes::list(paths: &[&str]) -> Vec<Route { url, file }>` (`app/**/page.tsx`, groupes `(x)`, segments `[id]`, `pages/**` hors `_app`/`_document`/`api`) ; panneau « Routes » (activité : bouton, clic → ouvre le fichier).

- [ ] **Step 1:** tests `channel::completion_lists_are_merged`, `channel::resolve_goes_back_to_origin_server`, `channel::single_capable_server_gets_the_request`, `channel::slow_server_gives_partial_results`, `next_routes::lists_app_and_pages_routes` → code → passent.
- [ ] **Step 2:** défauts `languages.toml`, Prettier, panneau Routes.
- [ ] **Step 3: Vérifier** avec les serveurs installés dans le scratchpad (`npm install --prefix <scratchpad>/servers @vtsls/language-server vscode-langservers-extracted @tailwindcss/language-server @taplo/cli`, `ABSINTHE_SERVERS_DIR`) sur `ui/` : complétion TS + classes Tailwind dans un `.tsx`, diagnostic ESLint si configuré, formatage, survol ; mémoire des serveurs relevée.
- [ ] **Step 4:** les 4 commandes ; **Commit** `feat(lsp): typescript, tailwind, eslint, prettier et canaux multi-serveurs`

### Task 8: Slint — 2c

**Files:**
- Create: `ui/src/lsp/semanticTokens.ts`
- Modify: `crates/lsp/src/languages.toml` (slint-lsp aussi pour `rust` si `Cargo.toml` contient `slint`), `ui/src/editor/languages.ts`

- [ ] **Step 1:** test TS `semanticTokens::decodes_relative_positions` → code → passe ; coloration par jetons sémantiques **uniquement** pour `.slint` (pas de grammaire Lezer).
- [ ] **Step 2:** diagnostics, complétion, survol pour `.slint` (par le canal) ; navigation Rust → `.slint` (`slint!{}` via le canal rust-analyzer + slint-lsp) ; « Aperçu Slint » (bouton du groupe d'éditeurs + menu, `workspace/executeCommand` `slint/showPreview`) ; tâche « Valider » = `cargo check` du projet.
- [ ] **Step 3: Vérifier** : non vérifiable sur la machine de l'assistant (slint-lsp absent, installation interdite) → ligne dans `docs/checklists/phase2.md` pour l'auteur.
- [ ] **Step 4:** les 4 commandes ; **Commit** `feat(slint): slint-lsp, coloration semantique et apercu`

### Task 9: Débogage, cœur (crate `absinthe-dap`) — 2d

*(choix de l'assistant : placé ici car le cahier ne le rattache à aucune phase.)*

**Files:** Create: `crates/dap/{Cargo.toml,src/lib.rs,src/session.rs,src/breakpoints.rs,src/launch.rs}` ; Modify: `Cargo.toml`, `crates/core/src/events.rs`

**Interfaces:**
- Cadrage : `absinthe_lsp::framing` (identique) ; lancement : `absinthe_lsp::process::Launcher`.
- `Session` (tâche tokio détenue par le cœur, indépendante des fenêtres) : `initialize` → `launch`/`attach` → `setBreakpoints` → `configurationDone` ; événements `stopped`/`continued`/`output`/`terminated` → `CoreEvent::Debug*` à toutes les fenêtres du projet ; requêtes `threads`, `stackTrace`, `scopes`, `variables`, `evaluate`, `continue`, `next`, `stepIn`, `stepOut`, `pause`, `disconnect`.
- `Breakpoints` par projet (persistés dans l'état du projet) : `shift(path, changes)` applique les `ChangeSet` collab (un point d'arrêt suit sa ligne).
- `launch.toml` (`.absinthe/launch.toml`) : configurations ; génération pour une cible Cargo (`cargo build --message-format=json` → chemin de l'exécutable) **créée avec confirmation** ; adaptateurs : codelldb (Rust), js-debug (Node/Next.js), installés selon la politique d'installation.
- [ ] **Step 1:** tests `dap::breakpoints_survive_document_edit_shift`, `dap::session_survives_window_close`, `dap::launch_toml_roundtrip`, `dap::cargo_target_executable_is_found` (fixture JSON) → code (adaptateur factice en mémoire, comme Task 2) → passent.
- [ ] **Step 2:** les 4 commandes ; **Commit** `feat(dap): sessions de debogage detenues par le coeur`

### Task 10: Débogage, interface — 2d

**Files:** Create: `src-tauri/src/debug.rs`, `ui/src/debug/{Breakpoints.ts,DebugToolbar.tsx,VariablesPanel.tsx,CallStackPanel.tsx,DebugConsole.tsx}` ; Modify: `ui/src/editor/EditorPanel.tsx`, `ui/src/workbench/{ActivityBar.tsx,keymap.ts}`

- [ ] **Step 1:** points d'arrêt dans la marge (clic + `F9`), ligne courante surlignée ; barre de contrôle (Continuer `F5`, Pas à pas principal `F10`, Entrer `F11`, Sortir `Maj+F11`, Arrêter `Maj+F5`) avec infobulles ; panneaux Variables, Pile d'appels, Console de débogage ; bouton « Déboguer » de la barre de titre (maquette : icône insecte) et entrée « Déboguer » des runnables (Task 6).
- [ ] **Step 2: Vérifier** : js-debug (fourni avec VS Code sur cette machine si présent, sinon `npm install --prefix` scratchpad) sur un script Node : arrêt, variables, pas à pas ; fermeture de la fenêtre pendant l'arrêt puis réouverture → session intacte. codelldb : vérification par l'auteur.
- [ ] **Step 3:** les 4 commandes ; **Commit** `feat(dap): interface de debogage`

### Task 11: Mesures et point de passage — 2d

- [ ] Mémoire (IDE + chaque serveur) et latence de complétion (p95 de la frappe à l'affichage de la liste) sur le projet AbsintheIDE, Windows ; procédure Mac 8 Go ; `docs/perf/phase2-windows.md`, gabarit macOS ; `docs/checklists/phase2.md` (dont Slint, codelldb, macOS) ; mise à jour de `HANDOFF.md` et du statut dans `README.md`.
- [ ] **Commit** `docs(phase2): mesures et liste de verification`
