# Phase 6 — Plugins, documentation, sécurité, optimisation, distribution : plan d'implémentation

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.
>
> **Révisé le 2026-12-04 par l'assistant pendant l'absence de l'auteur** (règle de révision, `README.md`). Conception :
> `docs/superpowers/specs/2026-12-04-phase6-extensibilite-design.md` (à valider par l'auteur). Les décisions marquées
> *(choix de l'assistant)* sont à confirmer. **Prérequis : Phases 3 et 4 faites** (registre de commandes et palette,
> raccourcis personnalisables, `absinthe_core::process`, analyseur de lignes de commande, trousseau `keyring`) ; la
> Phase 5 n'est pas requise (le trait `Fs` suffit pour qu'un plugin marche sur un projet distant). **La partie
> « identifiant et migration » de la Phase 7 (Task 1b) est avancée ici (Task 1)** : l'identifiant doit être définitif
> avant le premier installateur. Découpage d'exécution proposé : 6a = Tasks 1–4 (identité, journaux, diagnostic,
> réglages), 6b = Tasks 5–10 (plugins), 6c = Tasks 11–12 (installateurs, mises à jour), 6d = Tasks 13–16 (sécurité,
> performance, documentation, point de passage).

**Goal:** Ouvrir l'IDE aux plugins (langages, outils, thèmes, panneaux, intégrations) avec permissions et isolation réelles, les distribuer par un index signé, livrer des installateurs Windows/macOS « clé en main » édités par Seoloon avec des mises à jour automatiques signées qui gardent les serveurs livrés cohérents, ajouter journaux, diagnostic relu et import/export des réglages, puis durcir, optimiser et documenter.

**Architecture:** Crate `absinthe-plugins` sans Tauri : manifeste `absinthe-plugin.toml` (API versionnée à part, `api = "^1.0"`), état et permissions accordées dans `<données>/plugins/`, fusion des contributions déclaratives (intégré → plugins → utilisateur ; le `languages.toml` livré et les thèmes intégrés deviennent le plugin interne `absinthe.builtin`), hôte **wasmtime** (composants, WIT `absinthe:plugin@1`, WASI sans dossier ni réseau, une `Store` et un thread par plugin actif, interruption par époques, mémoire plafonnée) dont chaque fonction importée vérifie la permission accordée ; panneaux de plugins en `<iframe sandbox="allow-scripts">` servis par le protocole `absinthe-plugin://` avec CSP sans réseau, pont `postMessage` → WASM et kit cscl-ui ; distribution par paquets `.absplugin` (zip) et index statique signé (minisign/Ed25519). Côté application : identifiant `com.seoloon.absinthe` avec migration des données, `tracing` vers des fichiers tournants expurgés, paquet de diagnostic relu et jamais envoyé, réglages versionnés avec migrations et import/export, installateurs NSIS par utilisateur + MSI + DMG arm64/x64 non signés, `tauri-plugin-updater` à deux canaux (fichiers `stable.json` / `beta.json` publiés par un geste de l'auteur) qui met de côté les modules mis à jour devenus plus anciens que les versions livrées.

**Tech Stack:** `wasmtime` + `wasmtime-wasi` (composants, Cranelift) · `wit-bindgen` (plugins d'exemple et de test, cible `wasm32-wasip2`) · `semver` · `minisign-verify` (hôte) et `minisign` (outil `absinthe-plugin`) · `sha2` · `zip` · `tauri-plugin-updater` · `tauri-plugin-process` · bundler Tauri (NSIS, WiX, DMG) · `tracing`, `tracing-subscriber`, `tracing-appender` · `cargo deny` · mdBook · DOMPurify et `MarkdownText` (déjà là) · `@codemirror/legacy-modes` · cscl-ui.

**Spec:** cahier §2, §10, §12, §13, §15 ; `docs/superpowers/specs/2026-12-04-phase6-extensibilite-design.md`.

## Global Constraints

- **Documentation publique en anglais** (décision de l'auteur, 2026-12-07) : guide utilisateur, guide des plugins, référence de l'API (WIT), README des exemples. Remplace « en français » de la conception §10 et de la Task 15 ; l'interface reste en français.

- **Isolation** : un plugin n'atteint le monde que par les fonctions de l'hôte WIT ; chacune vérifie la permission accordée (`fs` limité à la racine du projet après résolution des liens, `process` = programmes listés sans shell, `network` = hôtes HTTPS listés, `documents`, `secrets` sous le service `com.seoloon.absinthe.plugin.<id>`). Refus → `host-error::denied`, journal du plugin, compteur visible ; jamais de rafale de boîtes de dialogue. WASI sans dossier ouvert, sans réseau, sans variables d'environnement. Panneaux : iframe sans `allow-same-origin`, aucun accès IPC ni réseau.
- **Accord explicite** : permissions montrées en français à l'installation (tout ou rien), retirables ensuite ; une mise à jour qui demande une permission nouvelle attend l'accord (la version actuelle reste active) ; aucun plugin installé, mis à jour ou activé en silence, ni à cause du contenu d'un dépôt. Un serveur LSP/DAP déclaré par un plugin est un programme lancé : sa commande doit être dans `permissions.process`.
- **Robustesse** : plugin incompatible (`api`), dépendance manquante ou cycle → désactivé avec la raison, jamais chargé « pour voir » ; dépassement de délai (époques : 5 s commande et panneau, 1 s événement et activation), de mémoire (256 Mo) ou piège → désactivé pour la session, IDE réactif, « Réactiver » proposé.
- **Raccourcis des plugins** : un raccourci intégré gagne toujours ; conflit signalé dans Réglages › Raccourcis ; combinaison qui demande AltGr sur AZERTY refusée. Couleurs des thèmes validées comme des couleurs (aucune autre valeur CSS).
- **Identité** : éditeur **Seoloon** partout (installateurs, mises à jour, « À propos », documentation) ; identifiant `com.seoloon.absinthe` fixé avant le premier installateur ; migration par **copie** (jamais de déplacement ni de suppression automatique de l'ancien dossier). Aucun autre éditeur que Seoloon nommé dans un texte nouveau (Phase 7, Task 1b) ; cscl-ui reste.
- **Mises à jour de l'IDE** : signées par la clé de l'updater (clé publique figée, HTTPS, pas de retour en arrière) ; vérification quotidienne au plus tôt 60 s après le démarrage (réglage, activé par défaut : seul accès réseau automatique de l'IDE) ; téléchargement et installation seulement sur action de l'utilisateur ; redémarrage par le chemin de fermeture existant (confirmations, arrêt de **tous** les processus enfants avant l'installation) ; mise à jour interrompue → l'IDE reste utilisable ou se répare en relançant l'installateur gardé ; un module mis à jour par l'utilisateur plus ancien que la version livrée est mis de côté et signalé. Les tests n'utilisent qu'une **clé de test** ; la vraie clé et sa sauvegarde sont des étapes de l'auteur.
- **Signature de code Apple (Developer ID, notarisation) et Windows : hors périmètre pour le moment (décision de l'auteur).** Conséquence : sur macOS, première ouverture par clic droit › Ouvrir (ou `xattr -dr com.apple.quarantine`), signature ad hoc ; sous Windows, avertissement SmartScreen. Documenté dans le guide d'installation. À reconsidérer si l'IDE est distribué au-delà de l'auteur.
- **Données** : réglages versionnés, migrés au chargement après sauvegarde `settings.v<N>.json.bak` ; champs inconnus conservés (retour à une version antérieure sans perte) ; import qui sauvegarde l'état actuel et s'annule ; fichier corrompu ou trop récent → refus, rien de changé. **Aucun secret** dans un journal, un paquet de diagnostic ou un export ; paquet de diagnostic relu par l'utilisateur et **jamais envoyé par l'IDE** ; aucune télémétrie.
- **Interface** : chaque action a une entrée visible et son raccourci dans l'infobulle, les menus et « Réglages » (`BINDINGS`, surcharges de la Phase 3) ; menus contextuels cscl-ui sur chaque ligne nouvelle (raccourcis en touches), menu natif bloqué ; raccourcis sûrs sur AZERTY : Plugins `Ctrl+Maj+X`, Documentation `F1` ; écrans sans maquette alignés sur l'onglet « Modules » et les listes de `Agents.png`, clair et sombre, captures 1440×900 relues (`HANDOFF.md`). Français.
- **Commandes Tauri `async`** ; jamais de verrou `Core` pendant un `await` ; ressources longues (hôtes WASM, panneaux) détenues par le cœur (ADR 0002).
- Budgets (conception §9, *proposés par l'assistant*) : + < 50 ms au démarrage avec 10 plugins déclaratifs ; activation WASM < 100 ms (cache) / < 1 s (première compilation) ; commande WASM < 5 ms ; < 10 Mo par plugin WASM actif ; `absinthe.exe` + < 15 Mo ; NSIS < 75 Mo ; paquet de diagnostic < 2 s hors du thread de l'interface ; aucune régression de l'ADR 0006.
- Hors phase (conception §1) : marketplace, Linux, mises à jour différentielles, télémétrie, synchronisation des réglages, extensions VS Code, grammaires TextMate / tree-sitter, binaires natifs téléchargés par un plugin, recommandations de plugins par un dépôt, plugins qui pilotent des agents, processus de plugins sur une machine distante.

## Review Focus

1. **Plugin malveillant qui lit `~/.ssh`, sort de la racine par `..` ou un lien symbolique, ou appelle le réseau sans permission** → refusé, journalisé, compté. → tests `host::denied_capability_is_blocked_and_logged`, `host::fs_escape_by_dotdot_and_symlink_is_denied`, `host::network_host_not_listed_is_denied` (Task 7).
2. **Plugin en boucle infinie ou qui épuise la mémoire** → interrompu, désactivé pour la session, IDE réactif. → tests `host::runaway_plugin_is_interrupted`, `host::memory_limit_traps_plugin` (Task 7).
3. **Deux plugins (ou un plugin et l'IDE) qui déclarent le même raccourci ou le même langage** → conflit affiché, l'intégré gagne. → test `contributions::conflicting_contributions_reported` (Task 5).
4. **Panneau de plugin qui tente l'IPC de Tauri, le réseau ou la navigation du parent** → impossible. → vérification CDP scriptée `scripts/test/plugin-panel-isolation.mjs` (Task 8, rejouée en Task 13).
5. **Paquet ou index falsifié** (zip-slip, bombe, SHA-256 fausse, signature d'index invalide, version révoquée) → refus clair, rien d'installé. → tests `package::zip_slip_and_symlinks_are_refused`, `package::size_limits_are_enforced`, `index::bad_signature_is_refused`, `index::revoked_version_disables_plugin` (Task 9).
6. **Mise à jour de plugin qui ajoute une permission** → l'ancienne version reste active jusqu'à l'accord. → test `state::update_with_new_permission_waits_for_grant` (Task 9).
7. **Mise à jour de l'IDE interrompue** (téléchargement coupé, signature falsifiée, installateur tué) → ancienne version utilisable ou réparation proposée. → test `update::pending_update_mismatch_offers_reinstall` (Task 12) + scénario de bout en bout documenté `docs/checklists/phase6-mise-a-jour.md` (Task 12).
8. **Module mis à jour par l'utilisateur plus ancien que la version livrée après une mise à jour de l'IDE** → mis de côté, signalé ; plus récent → gardé. → tests `modules::bundled_newer_than_override_wins`, `modules::newer_override_is_kept` (Task 12).
9. **Import de réglages anciens, futurs ou corrompus** → migration, refus clair ; réglages actuels conservés. → tests `settings::import_old_version_migrates`, `settings::import_newer_version_is_refused`, `settings::import_corrupt_keeps_current`, `settings::unknown_fields_survive_save` (Task 4).
10. **Secrets** → absents des journaux, du paquet de diagnostic et des exports. → tests `logs::secrets_are_redacted` (Task 2), `diagnostics::bundle_is_redacted` (Task 3), `settings::export_has_no_secret_values` (Task 4).
11. **Migration de l'identifiant** → tout est repris par copie, l'ancien dossier intact, rien d'écrasé si le nouveau existe. → tests `migrate::copies_old_data_dir_once`, `migrate::existing_new_dir_is_never_overwritten` (Task 1).

---

### Task 1: Identité Seoloon, identifiant `com.seoloon.absinthe`, migration des données — 6a

Avancée de la Phase 7 (Task 1b, décision de l'auteur du 2026-12-03 sur l'identifiant ; avancée *(choix de l'assistant)*, conception §2).

**Files:**
- Create: `crates/core/src/migrate.rs`, `crates/core/tests/migrate.rs`
- Modify: `src-tauri/tauri.conf.json` (`identifier`, `bundle.publisher`, `bundle.copyright`, `bundle.category`, `bundle.windows.wix.upgradeCode`), `ui/vite.verify.config.ts` et scripts de l'instance de vérification (`.verify`), `src-tauri/src/lib.rs` (migration avant tout accès aux données), `crates/core/src/lib.rs`, écran « À propos » s'il existe (sinon Task 12), `crates/lsp/src/config.rs` (exemple de chemin du test)

**Interfaces:**
```rust
pub struct MigrationReport { pub from: PathBuf, pub copied: Vec<PathBuf>, pub failed: Vec<(PathBuf, String)> }
/// Copie `old` vers `new` si `new` n'existe pas et `old` existe ; écrit `new/migrated-from.json`. Jamais de déplacement.
pub fn migrate_data_dir(old: &Path, new: &Path) -> io::Result<Option<MigrationReport>>;
pub fn migrate_keyring(old_service: &str, new_service: &str, names: &[String]) -> Vec<(String, Result<(), String>)>;
```
- Ancien identifiant : lu depuis une constante unique du crate (pas écrit ailleurs) ; dossiers concernés : données, configuration, données locales (modules mis à jour), journaux s'ils existent.
- Bandeau en cas d'échec partiel ; Réglages › Avancé : « Supprimer l'ancien dossier de données » (chemin, taille, confirmation).

- [ ] **Step 0:** `git grep -n` de l'ancien identifiant : liste exhaustive des endroits à changer (configuration, instance de vérification, tests, scripts de mesure) ; vérifier dans la documentation de Tauri 2 les dossiers dérivés de l'identifiant sous Windows et macOS et la clé `wix.upgradeCode`.
- [ ] **Step 1 (Review Focus 11) :** tests `migrate::copies_old_data_dir_once` (arborescence factice : réglages, `projects/`, `servers/<module>`, `agents/` ; second appel = rien), `migrate::existing_new_dir_is_never_overwritten`, `migrate::partial_failure_is_reported_and_startup_continues` (fichier verrouillé ou sans droit), `migrate::old_dir_is_left_untouched` (empreintes avant/après) → échouent → code → passent.
- [ ] **Step 2:** configuration Tauri, instance de vérification, branchement au démarrage, trousseau (noms de service des Phases 4–5 recopiés), bandeau, entrée de Réglages.
- [ ] **Step 3: Vérifier** avec `APPDATA` / `LOCALAPPDATA` redirigés vers le dossier temporaire et un faux dossier de l'ancien identifiant : l'app démarre, projets récents, dispositions et modules mis à jour repris ; jamais le dossier réel de l'auteur.
- [ ] **Step 4:** les 4 commandes (`cargo test --workspace`, `cargo clippy --workspace --all-targets -- -D warnings`, `pnpm -C ui typecheck`, `pnpm -C ui test`) ; **Commit** `feat(app): identifiant com.seoloon.absinthe, editeur Seoloon et migration des donnees par copie`

### Task 2: Journaux, plantages, bornes d'erreur — 6a

**Files:**
- Create: `crates/core/src/logging.rs` (expurgation, sans dépendance à Tauri), `crates/core/tests/logging.rs`, `src-tauri/src/logs.rs`, `ui/src/lib/ErrorBoundary.tsx`, `ui/src/lib/reportError.ts`
- Modify: `Cargo.toml` (`tracing`, `tracing-subscriber`, `tracing-appender`), `src-tauri/src/lib.rs` (initialisation avant tout, crochet de panique, rapport du plantage précédent), crates qui utilisent `eprintln!` (→ `tracing`), `ui/src/dock/*` (une borne d'erreur par panneau), `ui/src/main.tsx` (`window.onerror`, `unhandledrejection`), `crates/core/src/settings.rs` (niveau de journal), panneau Sortie (canal « AbsintheIDE »)

**Interfaces:**
- `logging::redact(line: &str) -> Cow<str>` (motifs de la conception §7) et `RedactingWriter` ; fichiers quotidiens dans le dossier de journaux de l'app, 7 fichiers / 50 Mo au plus ; `ABSINTHE_LOG` surcharge le réglage.
- Commandes : `log_frontend(level, message, stack)` (20 par minute au plus), `logs_open_folder()`, `last_crash() -> Option<CrashReport>`.
- Crochet de panique : `crash-<date>.txt` (message, trace, version, OS, 200 dernières lignes) ; au démarrage suivant : bandeau « AbsintheIDE s'est fermé de façon inattendue » (Voir le rapport, Créer un paquet de diagnostic — Task 3).
- `ErrorBoundary` : « Ce panneau a rencontré une erreur » + « Recharger le panneau » + « Copier l'erreur », menu contextuel cscl-ui.

- [ ] **Step 1 (Review Focus 10) :** tests `logs::secrets_are_redacted` (chaque motif, URL avec identifiants, en-tête `Authorization`), `logs::rotation_caps_files_and_size`, `logs::panic_writes_crash_report` (sous-processus de test qui panique) ; test TS `reportError::rate_limits_frontend_errors` → échouent → code → passent.
- [ ] **Step 2:** initialisation, remplacement des `eprintln!`, bornes d'erreur, canal Sortie, réglage du niveau, entrées « Ouvrir le dossier des journaux » (Réglages, palette).
- [ ] **Step 3: Vérifier** (instance de vérification, CDP) : un panneau qui lève une erreur affiche la borne et la fenêtre reste utilisable ; panique provoquée (commande de test en build debug uniquement) → rapport et bandeau au redémarrage ; journal visible dans Sortie ; capture de la borne d'erreur, clair et sombre.
- [ ] **Step 4:** les 4 commandes ; **Commit** `feat(app): journaux tournants expurges, rapports de plantage et bornes d'erreur par panneau`

### Task 3: Paquet de diagnostic relu avant partage — 6a

**Files:**
- Create: `crates/core/src/diagnostics.rs`, `crates/core/tests/diagnostics.rs`, `src-tauri/src/diagnostics.rs`, `ui/src/settings/DiagnosticsDialog.tsx`
- Modify: `src-tauri/src/lib.rs`, `ui/src/settings/SettingsPanel.tsx` (Réglages › À propos), palette, bandeau de plantage

**Interfaces:**
```rust
pub struct BundleFile { pub name: String, pub content: Vec<u8>, pub included: bool }
pub fn build_bundle(inputs: &DiagnosticInputs) -> Vec<BundleFile>;   // system.txt, settings.json, plugins.txt, modules.txt, servers.txt, logs/*, crashes/*
pub fn sanitize_paths(text: &str, home: &Path, user: &str) -> String; // ~ et <utilisateur>
pub fn write_zip(files: &[BundleFile], note: &str, dest: &Path) -> io::Result<()>;
```
- Commandes : `diagnostics_prepare() -> Vec<{ name, size, preview }>` (hors du thread de l'interface), `diagnostics_save(selection, note, dest)` (après la boîte d'enregistrement), `open_issue_page()` (navigateur, sans données).
- Boîte : liste des fichiers (case, taille, contenu consultable en lecture seule), champ libre, « Enregistrer le zip… », « Ouvrir un ticket » ; menus contextuels (Afficher, Retirer du paquet, Copier).

- [ ] **Step 1 (Review Focus 10) :** tests `diagnostics::bundle_is_redacted` (journaux contenant des secrets de test et le dossier personnel), `diagnostics::unchecked_files_are_not_written`, `diagnostics::prepare_large_logs_under_2s` (50 Mo de journaux) → échouent → code → passent.
- [ ] **Step 2:** commandes, boîte, entrées (Réglages › À propos, bandeau de plantage, palette).
- [ ] **Step 3: Vérifier** : paquet préparé, un fichier décoché absent du zip, aucun chemin `C:\Users\<nom>` ni secret de test dans le zip (recherche automatique) ; capture de la boîte, clair et sombre.
- [ ] **Step 4:** les 4 commandes ; **Commit** `feat(app): paquet de diagnostic expurge, relu avant enregistrement, jamais envoye`

### Task 4: Réglages versionnés, import et export — 6a

**Files:**
- Create: `crates/core/src/settings_io.rs`, `crates/core/tests/settings_io.rs`, `ui/src/settings/ImportExport.tsx`
- Modify: `crates/core/src/settings.rs` (`version`, migrations, `#[serde(flatten)] extra`), `crates/core/src/persist.rs` (sauvegardes `<données>/backups/`, 5 dernières), `src-tauri/src/settings.rs`, `ui/src/settings/SettingsPanel.tsx` (Réglages › Avancé), palette

**Interfaces:**
```rust
pub const SETTINGS_VERSION: u32;
pub fn migrate(value: serde_json::Value) -> Result<(Settings, Option<u32 /* version d'origine */>), SettingsError>;
pub struct Export { pub format: String, pub version: u32, pub app: String, pub exported_at: String, pub parts: BTreeMap<Part, serde_json::Value> }
pub enum Part { Settings, Keybindings, Languages, Agents, Mcp, AgentRules, Layouts, Themes, Plugins }
pub fn export(sources: &Sources, parts: &[Part]) -> Export;              // références au trousseau seulement
pub fn preview(current: &Sources, file: &[u8]) -> Result<ImportPreview { per_part: Vec<(Part, Summary)>, missing_secrets: Vec<String>, plugins: Vec<PluginRef> }, ImportError>;
pub fn apply(current: &mut Sources, file: &[u8], parts: &[Part], backups: &Path) -> Result<BackupId, ImportError>;
pub fn undo(backups: &Path, id: BackupId) -> Result<(), ImportError>;
```
- `ImportError` : `Corrupt`, `NotASettingsFile`, `TooNew { file_version, supported }` — dans les trois cas rien n'est modifié.
- Plugins listés : installés ensuite un par un par le chemin normal (Task 9), jamais par l'import lui-même.

- [ ] **Step 1 (Review Focus 9, 10) :** tests `settings::import_old_version_migrates` (fixture v0 = `settings.json` actuel sans version), `settings::import_newer_version_is_refused`, `settings::import_corrupt_keeps_current`, `settings::unknown_fields_survive_save`, `settings::migration_writes_backup_first`, `settings::export_has_no_secret_values`, `settings::undo_restores_previous_state` → échouent → code → passent.
- [ ] **Step 2:** commandes `settings_export(parts, dest)`, `settings_import_preview(path)`, `settings_import_apply(path, parts)`, `settings_import_undo(id)` ; écran (parties cochables, aperçu, secrets à ressaisir, plugins à installer), menus contextuels.
- [ ] **Step 3: Vérifier** : export puis import sur une seconde instance de vérification (dossier de données temporaire) : réglages, raccourcis, dispositions repris ; « Annuler l'import » ; fichier tronqué refusé sans changement ; captures clair et sombre.
- [ ] **Step 4:** les 4 commandes ; **Commit** `feat(settings): reglages versionnes avec migrations, import et export sans secrets`

### Task 5: Crate `absinthe-plugins` — manifeste, état, dépendances, contributions, plugin interne — 6b

**Files:**
- Create: `crates/plugins/{Cargo.toml,src/lib.rs,src/manifest.rs,src/state.rs,src/deps.rs,src/contributions.rs,src/theme.rs,src/snippets.rs,src/builtin.rs}`, `crates/plugins/tests/{manifest.rs,deps.rs,contributions.rs,fixtures/**}`
- Modify: `Cargo.toml` (membre `crates/plugins`), `crates/lsp/src/config.rs` (fusion intégré → plugins → utilisateur), `src-tauri/src/{lib.rs,plugins.rs (nouveau),lsp.rs}`

**Interfaces:**
```rust
pub struct PluginManifest { pub id: PluginId, pub name: String, pub version: semver::Version, pub publisher: String, pub description: String,
  pub license: Option<String>, pub repository: Option<String>, pub api: semver::VersionReq, pub activation: Vec<Activation>,
  pub wasm: Option<PathBuf>, pub dependencies: BTreeMap<PluginId, semver::VersionReq>, pub permissions: Permissions, pub contributes: Contributions }
pub enum Activation { Startup, Language(String), Command(String), File(String /* glob */) }
pub struct Permissions { pub process: Vec<String>, pub network: Vec<String>, pub fs: Vec<FsAccess>, pub documents: Vec<DocAccess>, pub secrets: bool }
pub struct Contributions { pub languages: Option<PathBuf>, pub themes: Vec<ThemeDecl>, pub keybindings: Vec<KeybindingDecl>, pub snippets: Vec<SnippetDecl>,
  pub commands: Vec<CommandDecl /* terminal: Option<Vec<String>> | wasm */>, pub menus: Vec<MenuDecl>, pub panels: Vec<PanelDecl> }
pub fn load_manifest(dir: &Path) -> Result<PluginManifest, ManifestError /* avec ligne */>;
pub struct PluginState { /* <données>/plugins/state.json : activé, source, version précédente, permissions accordées + empreinte du manifeste, désactivations par projet */ }
pub enum Status { Active, Disabled, DisabledForProject, Incompatible { needs: VersionReq, have: Version }, MissingDependency { id, req }, Cycle(Vec<PluginId>), Failed(String) }
pub fn resolve(installed: &[PluginManifest], state: &PluginState, api: &Version, project: Option<&ProjectKey>) -> Vec<(PluginId, Status)>;
pub struct Merged { pub languages: absinthe_lsp::config::Registry, pub themes: Vec<Theme>, pub keybindings: Vec<PluginBinding>, pub snippets: Vec<Snippet>,
  pub commands: Vec<PluginCommand>, pub menus: Vec<PluginMenu>, pub panels: Vec<PluginPanel>, pub conflicts: Vec<Conflict> }
pub fn merge(builtin: &PluginManifest, active: &[&PluginManifest], user_languages: Option<&str>) -> Merged;
pub fn validate_theme(tokens: &serde_json::Value) -> Result<Theme, ThemeError>;  // couleurs seulement
```
- Serveurs déclarés par un plugin : commande absente de `permissions.process` → contribution refusée et signalée.
- `builtin.rs` : manifeste du plugin interne `absinthe.builtin` (le `languages.toml` livré par `include_str!`, thèmes clair et sombre) ; ni désactivable ni désinstallable.

- [ ] **Step 1 (Review Focus 3) :** tests `manifest::parses_full_example`, `manifest::rejects_bad_id_and_reports_line`, `manifest::rejects_incompatible_api`, `deps::missing_dependency_disables_plugin`, `deps::cycle_is_reported`, `deps::disabled_for_project_only`, `contributions::conflicting_contributions_reported` (raccourci de l'IDE et d'un plugin, même langage dans deux plugins), `contributions::server_without_process_permission_is_refused`, `contributions::builtin_then_plugins_then_user_order`, `theme::non_color_values_are_rejected` (`url(...)`, `;}`, `expression(`) → échouent → code → passent.
- [ ] **Step 2:** branchement dans `src-tauri` : lecture des manifestes des plugins activés au démarrage (aucun moteur WASM), registre des langages fusionné, événement `PluginsChanged { merged }` ; le `languages.toml` livré passe par le plugin interne sans changement de comportement (tests LSP existants verts).
- [ ] **Step 3:** les 4 commandes ; **Commit** `feat(plugins): manifeste, etat, dependances et fusion des contributions declaratives`

### Task 6: Contributions déclaratives dans l'interface — 6b

**Files:**
- Create: `ui/src/plugins/{contributions.ts,contributions.test.ts,themes.ts,snippets.ts}`
- Modify: `ui/src/workbench/keymap.ts` (raccourcis de plugins dans `BINDINGS` avec provenance, validation AZERTY réutilisée), Réglages › Raccourcis (conflits), `ui/src/settings/SettingsForm.tsx` (liste de thèmes), `ui/src/editor/cmTheme.ts` (couleurs de coloration depuis les jetons), éditeur (extraits, `@codemirror/legacy-modes` pour `highlight`), palette (commandes des plugins), menus contextuels (`editor`, `editor-tab`, `explorer`, `problems`), `ui/package.json` (`@codemirror/legacy-modes`)

**Interfaces:**
- `contributions.ts` (pur) : `pluginBindings(merged, builtin: Binding[]) -> { bindings: Binding[], conflicts }` ; `applyTheme(theme)` (variables CSS sur `documentElement`, valeurs déjà validées par le cœur) ; `pluginMenuItems(where, context) -> MenuEntry[]` (groupe du plugin en bas, raccourcis en touches) ; `runPluginCommand(cmd, context)` (terminal : `plugin_run_terminal_command` côté cœur, variables substituées en arguments séparés ; wasm : Task 7).
- Commandes Tauri : `plugins_merged()`, `plugin_run_terminal_command(plugin, command, context)`.

- [ ] **Step 1:** tests TS `contributions::builtin_binding_wins_and_conflict_is_listed`, `contributions::altgr_binding_is_rejected`, `contributions::menu_items_only_target_own_commands`, `snippets::vscode_snippet_body_converts` → échouent → code → passent ; test Rust `terminal_command::variables_are_separate_arguments` (`${file}` contenant des espaces et `;`).
- [ ] **Step 2:** thèmes, raccourcis, extraits, coloration par mode hérité, commandes dans la palette, menus.
- [ ] **Step 3: Vérifier** avec un plugin déclaratif de test chargé depuis un dossier (thème, langage Lua par `legacy-modes`, raccourci en conflit, extrait, commande terminal) : thème appliqué à toutes les fenêtres, conflit visible dans Réglages, extrait proposé, commande lancée dans un terminal visible ; captures clair et sombre.
- [ ] **Step 4:** les 4 commandes ; **Commit** `feat(plugins): themes, raccourcis, extraits, commandes et menus des plugins dans l'interface`

### Task 7: Hôte WebAssembly (wasmtime, WIT, capacités, limites) — 6b

**Files:**
- Create: `crates/plugins/wit/absinthe-plugin.wit` (conception §3.4), `crates/plugins/src/host/{mod.rs,engine.rs,instance.rs,caps.rs,paths.rs,http.rs,process.rs}`, `crates/plugins/tests/{host.rs,support/build_fixture.rs}`, `crates/plugins/tests/fixtures/wasm/{hello,runaway,greedy,snoop,net}/` (petits crates Rust `wit-bindgen`)
- Modify: `crates/plugins/{Cargo.toml (wasmtime, wasmtime-wasi),src/lib.rs}`, `rust-toolchain.toml` (`targets = ["wasm32-wasip2"]`), `.github/workflows/ci.yml` si la cible doit être ajoutée explicitement, `src-tauri/src/plugins.rs` (implémentation du trait `PluginHost`)

**Interfaces:**
```rust
pub trait PluginHost: Send + Sync {          // implémenté dans src-tauri : documents du cœur, Fs du projet, notifications, panneaux, trousseau
  fn document_text(&self, path: &str) -> Result<String, HostError>;
  fn apply_edits(&self, path: &str, edits: Vec<TextEdit>) -> Result<(), HostError>;
  fn active_document(&self) -> Option<String>; fn selection(&self) -> Option<String>;
  fn project_root(&self) -> Option<PathBuf>; fn fs(&self) -> Arc<dyn absinthe_core::fs::Fs>;
  fn notify(&self, plugin: &PluginId, level: Level, msg: &str); fn pick(&self, plugin: &PluginId, title: &str, items: Vec<String>) -> BoxFuture<'_, Option<u32>>;
  fn post_to_panel(&self, plugin: &PluginId, panel: &str, msg: String);
  fn secret(&self, service: &str, name: &str) -> Result<Option<String>, HostError>; fn set_secret(&self, service: &str, name: &str, v: Option<&str>) -> Result<(), HostError>;
}
pub struct WasmRuntime { /* Engine créé au premier besoin, minuteur d'époques 100 ms, cache .cwasm */ }
impl WasmRuntime {
  pub fn activate(&self, manifest: &PluginManifest, grants: &Permissions, host: Arc<dyn PluginHost>) -> BoxFuture<'_, Result<PluginHandle, PluginError>>;
}
impl PluginHandle {   // thread dédié + file de messages
  pub async fn run_command(&self, id: &str, args_json: String) -> Result<String, PluginError>;
  pub async fn on_event(&self, e: Event); pub async fn panel_message(&self, panel: &str, msg: String) -> Result<Option<String>, PluginError>;
  pub fn denied_count(&self) -> u32; pub async fn deactivate(self);
}
pub enum PluginError { Timeout, OutOfMemory, Trap(String), Denied(String), Disabled }
```
- `paths.rs` : résolution des chemins du plugin contre la racine (canonicalisation, `..`, liens, jonctions, UNC, `\\?\`, `C:relatif`, flux `:`, noms réservés).
- `http.rs` : `reqwest`, HTTPS seulement, hôte exact, redirections revérifiées, 30 s, 50 Mo. `process.rs` : `absinthe_core::process::command`, programme résolu dans le `PATH`, pas de shell, plafond 10 min ; projet distant → refus.
- Échéances : 5 s (`run-command`, `on-panel-message`), 1 s (`on-event`, `activate`) ; mémoire 256 Mo ; à l'échec : plugin désactivé pour la session (`Status::Failed`), notification « Voir le journal » / « Réactiver ».
- Activation à la demande par les événements du manifeste (`language:`, `command:`, `file:`, `startup`).

- [ ] **Step 0 (revérification) :** version stable de `wasmtime`, API du modèle de composants (`bindgen!`, `Linker`, `ResourceLimiter`, `epoch_deadline_*`), configuration minimale de `wasmtime-wasi` p2 sans dossier ni réseau ; mesurer la taille ajoutée à `absinthe.exe` (fonctionnalités par défaut retirées) et la noter pour la Task 14.
- [ ] **Step 1 (Review Focus 1, 2) :** tests `host::hello_activates_and_runs_command`, `host::denied_capability_is_blocked_and_logged` (`snoop` lit `~/.ssh/id_ed25519` puis écrit sans `fs:write`), `host::fs_escape_by_dotdot_and_symlink_is_denied`, `host::granted_fs_read_limited_to_project`, `host::network_host_not_listed_is_denied` (serveur HTTP local), `host::process_not_listed_is_denied_and_no_shell`, `host::runaway_plugin_is_interrupted` (boucle infinie : `Timeout` en < 6 s, autre plugin toujours servi), `host::memory_limit_traps_plugin`, `host::wasi_has_no_preopened_dirs_or_env`, `host::compiled_module_is_cached` → échouent → code → passent. Les fixtures sont compilées par `support/build_fixture.rs` (`cargo build --target wasm32-wasip2 --release`, résultat mis en cache dans `target/`).
- [ ] **Step 2:** branchement `src-tauri` (hôte, commandes `plugin_run_command`, événements du cœur → `on-event`), commandes WASM dans la palette, compteur d'accès refusés exposé.
- [ ] **Step 3:** les 4 commandes ; **Commit** `feat(plugins): hote webassembly a capacites, limites de temps et de memoire`

### Task 8: Panneaux de plugins (iframe isolée, pont, kit cscl-ui) — 6b

**Files:**
- Create: `src-tauri/src/plugin_scheme.rs`, `src-tauri/resources/plugin-kit/{kit.js,kit.css}`, `ui/src/plugins/{PluginPanel.tsx,bridge.ts,bridge.test.ts}`, `scripts/test/plugin-panel-isolation.mjs`
- Modify: `src-tauri/src/lib.rs` (`register_asynchronous_uri_scheme_protocol("absinthe-plugin", …)`), `src-tauri/tauri.conf.json` (CSP : `frame-src` du protocole), `crates/core/src/registry.rs` (`PanelKind::Plugin { plugin, panel }`), `ui/src/dock/*` (création, restauration, détachement), `ui/src/workbench/*` (ouverture depuis la palette et l'écran Plugins)

**Interfaces:**
- Protocole : chemin résolu dans `<données>/plugins/<id>/<version>/` seulement (même `paths.rs` que la Task 7), `/_absinthe/kit.{js,css}` servis par l'hôte, CSP de la conception §3.5 en en-tête, types MIME par extension, 404 sinon.
- `PluginPanel.tsx` : `<iframe sandbox="allow-scripts" src=…>` ; `bridge.ts` (pur) : accepte un message seulement si `event.source` est l'iframe du panneau, taille ≤ 1 Mo ; types `post`, `contextMenu`, `key`, `state.get/set` ; relaie `plugin_panel_message(plugin, panel, msg)` et les `post-to-panel` reçus (`CoreEvent::PluginPanelMessage`).
- `kit.js` : `absinthe.post`, `absinthe.onMessage`, `absinthe.contextMenu(items)`, `absinthe.state`, transmission des touches de `BINDINGS` ; `kit.css` : jetons cscl-ui du thème courant (mis à jour au changement de thème), classes de base.

- [ ] **Step 1:** tests TS `bridge::rejects_messages_from_other_sources`, `bridge::oversized_message_is_dropped`, `bridge::binding_keys_are_forwarded` ; test Rust `scheme::path_traversal_is_404_and_csp_header_is_set` → échouent → code → passent.
- [ ] **Step 2:** protocole, panneau, pont, kit, `PanelKind::Plugin` (déplacement, détachement, restauration).
- [ ] **Step 3 (Review Focus 4) : Vérifier** avec un plugin de test (panneau + WASM `hello`) : message aller-retour, menu contextuel cscl-ui, `Ctrl+K` depuis le panneau ouvre la palette, panneau détaché dans une autre fenêtre puis restauré ; `plugin-panel-isolation.mjs` (CDP) : dans l'iframe, `window.__TAURI_INTERNALS__` absent, `fetch` vers l'IPC et vers un serveur HTTP local refusés, `top.location` non modifiable ; captures clair et sombre.
- [ ] **Step 4:** les 4 commandes ; **Commit** `feat(plugins): panneaux de plugins isoles avec pont vers le webassembly et kit cscl-ui`

### Task 9: Distribution des plugins et écran « Plugins » — 6b

**Files:**
- Create: `crates/plugins/src/{package.rs,index.rs,install.rs,update.rs}`, `crates/plugins/src/bin/absinthe-plugin.rs` (`pack`, `index add`, `index sign`), `crates/plugins/tests/{package.rs,index.rs,install.rs}`, `crates/plugins/keys/official-index.pub` (clé de test tant que l'auteur n'a pas fourni la vraie : voir Task 16), `ui/src/settings/{PluginsPanel.tsx,PermissionsDialog.tsx}`, `ui/src/plugins/permissionText.ts`
- Modify: `crates/plugins/{Cargo.toml (zip, sha2, minisign-verify, minisign),src/state.rs}`, `src-tauri/src/plugins.rs`, `ui/src/settings/SettingsPanel.tsx`, `ui/src/workbench/keymap.ts` (`plugins` : `Ctrl+Maj+X`), palette

**Interfaces:**
```rust
pub fn extract(pkg: &Path, dest: &Path, limits: Limits /* 100 Mo, 500 Mo, 20 000 fichiers */) -> Result<PluginManifest, PackageError>;
pub struct Index { pub plugins: Vec<IndexPlugin { id, name, description, publisher, repository, versions: Vec<IndexVersion { version, api, url, sha256, size, permissions, revoked: Option<String> }> }> }
pub fn verify_index(json: &[u8], sig: &[u8], pubkey: &str) -> Result<Index, IndexError>;
pub enum Source { Index { index: String }, File(PathBuf), Folder(PathBuf) /* DEV, lié */, Git { url: String, tag: String } }
pub async fn plan_install(source: Source, have: &[PluginManifest], indexes: &[Index]) -> Result<InstallPlan { plugin, deps: Vec<…>, permissions: Vec<Permission>, unverified: bool }, InstallError>;
pub async fn install(plan: InstallPlan, granted: Permissions, root: &Path) -> Result<(), InstallError>;  // version précédente gardée
pub fn updates(installed: &[PluginManifest], state: &PluginState, indexes: &[Index]) -> Vec<Update { id, from, to, new_permissions: Vec<Permission> }>;
pub fn uninstall(id: &PluginId, root: &Path, remove_data: bool) -> io::Result<()>;
pub fn rollback(id: &PluginId, root: &Path) -> Result<(), InstallError>;
```
- Index officiel (`seoloon/absinthe-plugins`) et index ajoutés par l'utilisateur (`<config>/plugin-indexes.toml` : URL + clé publique) ; lus à l'ouverture de « Parcourir » et à la vérification quotidienne (Task 12), gardés 24 h.
- Écran Réglages › Plugins : onglets **Installés** (état, source et badges « non vérifié » / « index tiers » / DEV, permissions accordées et retirables, accès refusés, activer / désactiver / pour ce projet, version précédente, désinstaller + « Supprimer aussi ses données »), **Parcourir** (index), **Mises à jour** (« Tout mettre à jour », nouvelles permissions en évidence) ; « Installer… » (fichier, dossier DEV, URL git) ; « Recharger » pour les plugins DEV ; menus contextuels sur chaque ligne.
- `PermissionsDialog` : chaque permission en français avec son risque (`permissionText.ts`), réseau `*` en rouge ; tout ou rien.

- [ ] **Step 1 (Review Focus 5, 6) :** tests `package::zip_slip_and_symlinks_are_refused`, `package::size_limits_are_enforced`, `index::bad_signature_is_refused`, `index::sha256_mismatch_is_refused`, `index::revoked_version_disables_plugin`, `state::update_with_new_permission_waits_for_grant`, `install::dependencies_are_planned_together`, `install::rollback_restores_previous_version`, `install::git_source_uses_highest_semver_tag` (dépôt local temporaire, `-c commit.gpgsign=false` dans le test), `tool::pack_then_index_sign_roundtrip` ; test TS `permissionText::every_permission_has_french_text` → échouent → code → passent.
- [ ] **Step 2:** commandes Tauri (`plugins_list`, `plugins_browse`, `plugin_plan_install`, `plugin_install`, `plugin_set_enabled`, `plugin_revoke_permission`, `plugin_uninstall`, `plugin_rollback`, `plugins_updates`), écran, boîte des permissions, raccourci, palette.
- [ ] **Step 3: Vérifier** avec un index de test signé par une clé de test servi en local (`python -m http.server` dans le dossier temporaire) : parcourir, installer avec permissions, mise à jour qui ajoute une permission (attente), révocation, désinstallation ; installation depuis un dossier (DEV, rechargement) et depuis un dépôt git local ; captures clair et sombre.
- [ ] **Step 4:** les 4 commandes ; **Commit** `feat(plugins): paquets, index signe, installation, mises a jour et ecran plugins`

### Task 10: Plugins d'exemple officiels — 6b

**Files:**
- Create: `examples/plugins/{theme-nuit,langage-lua,compteur-wasm,apercu-panneau}/` (un plugin par niveau : déclaratif thème, déclaratif langage + serveur + commande terminal, WASM en Rust avec commande et événement, panneau + WASM), `examples/plugins/README.md`, `.github/workflows/plugins.yml` (construction `wasm32-wasip2`, `absinthe-plugin pack`, tests de chargement)
- Modify: `crates/plugins/tests/examples.rs` (chaque exemple se charge, s'active, répond)

- [ ] **Step 1:** test `examples::all_examples_load_and_activate` → échoue → exemples → passe.
- [ ] **Step 2:** CI des exemples (Windows et macOS) ; paquets produits en artefacts.
- [ ] **Step 3: Vérifier** : les quatre installés depuis leurs paquets dans l'instance de vérification ; capture du panneau d'exemple, clair et sombre.
- [ ] **Step 4:** les 4 commandes ; **Commit** `feat(plugins): plugins d'exemple des trois niveaux construits par la ci`

### Task 11: Installateurs et flux de publication — 6c

Révisée le 2026-12-06 à la demande de l'auteur : **les builds de publication se font sur ses machines** (Windows pour NSIS/MSI, Mac pour les DMG), jamais par GitHub Actions ; GitHub ne sert qu'à héberger les publications et les fichiers de l'updater. La clé de l'updater reste sur les machines de l'auteur (variables d'environnement au moment du build), jamais dans un secret GitHub.

**Files:**
- Create: `scripts/release/{bump.mjs,build.mjs,upload.mjs,publish-channel.mjs,check-versions.mjs}`, `src-tauri/nsis/hooks.nsh` (`NSIS_HOOK_PREINSTALL` : vider `servers/`), `CHANGELOG.md`
- Modify: `src-tauri/tauri.conf.json` (`bundle.targets` = `nsis`, `msi`, `dmg`, `app` ; `windows.nsis` : `installMode = "currentUser"`, langue française, `installerHooks` ; `windows.webviewInstallMode = embedBootstrapper` ; `windows.wix.language = "fr-FR"` ; `macOS.signingIdentity = "-"`, `minimumSystemVersion`), `scripts/fetch-servers.mjs` (plateforme cible en argument : DMG Intel construit sur Apple Silicon), `package.json` (scripts `release:build`, `release:upload`, `release:channel`)

**Interfaces:**
- `bump.mjs <version>` : `tauri.conf.json`, `Cargo.toml` (espace de travail et `src-tauri`), `ui/package.json`, section vide de `CHANGELOG.md` ; `check-versions.mjs` échoue si elles divergent.
- `build.mjs` (lancé par l'auteur sur sa machine, version vérifiée par `check-versions.mjs`, arbre Git propre et étiquette `v<version>` sur `HEAD`) : sous Windows → NSIS (+ MSI si la version n'a pas de suffixe) ; sur le Mac → `aarch64-apple-darwin` et `x86_64-apple-darwin` (DMG + `.app.tar.gz`) ; artefacts de l'updater signés par `TAURI_SIGNING_PRIVATE_KEY` / `TAURI_SIGNING_PRIVATE_KEY_PASSWORD` lues dans l'environnement de l'auteur (absentes → arrêt avec explication) ; fragment `latest-<plateforme>.json` à côté des artefacts ; sortie sous `D:\DEV\_build\release\<version>` (ou l'équivalent sur le Mac).
- `upload.mjs <version>` : crée ou complète la publication GitHub **brouillon** `v<version>` avec la section du `CHANGELOG.md` et envoie les artefacts de la machine courante (`gh release upload`) ; lancé une fois sur chaque machine.
- **Pages de l'installateur Windows** (demande de l'auteur, 2026-12-06) : licence **MIT** affichée et acceptée
  (`bundle.licenseFile` → `LICENSE` à la racine, à créer : le dépôt est encore `license = "UNLICENSED"` dans
  `Cargo.toml`, à passer en `MIT` partout, `ui/package.json` compris) ; **choix du dossier d'installation** (page
  « Dossier » de NSIS, défaut `%LOCALAPPDATA%\Programs\Absinthe`, toujours par utilisateur) ; **options à cocher** :
  « Ajouter « Ouvrir avec Absinthe » au menu clic droit » (cochée par défaut) et « Créer un raccourci sur le Bureau »
  (décochée) — page de composants par modèle NSIS personnalisé (`windows.nsis.template`) ou par `installerHooks` si
  Tauri 2 suffit (Step 0) ; le choix est mémorisé pour les mises à jour (une mise à jour silencieuse ne rajoute pas ce
  qui a été décoché) et la désinstallation retire ce qui a été posé.
- **« Ouvrir avec Absinthe »** (demande de l'auteur, 2026-12-06) : Windows → entrées de menu contextuel par utilisateur,
  **si l'option est cochée**, posées par l'installateur NSIS (`HKCU\Software\Classes\Directory\shell`, `Directory\Background\shell` et
  `SystemFileAssociations\<ext>\shell` pour les fichiers de code : `.md .json .jsonc .toml .yaml .yml .rs .ts .tsx .js
  .jsx .mjs .cjs .html .css .scss .py .go .sql .slint .sh .ps1 .txt …`, liste dans `tauri.conf.json`), retirées à la
  désinstallation ; Windows 11 : le menu classique (« Afficher plus d'options ») suffit, le menu moderne demande un
  paquet signé (noté, pas fait). macOS → `CFBundleDocumentTypes` (rôle Editor, sans prise de possession par défaut)
  pour les mêmes extensions, « Ouvrir avec › Absinthe ». L'IDE reçoit le chemin par l'instance unique existante :
  dossier → projet, fichier → ouvert dans le projet qui le contient, sinon dans une fenêtre sans projet.
- `publish-channel.mjs <version> <stable|beta>` : assemble `stable.json` / `beta.json` (clés `windows-x86_64-nsis`, `windows-x86_64-msi`, `darwin-aarch64`, `darwin-x86_64`) depuis la publication et les dépose dans la publication permanente `updates` (`gh release upload --clobber`) ; à lancer par l'auteur une fois le brouillon relu et publié.

- [ ] **Step 0 (revérification) :** clés de configuration NSIS / WiX / DMG et `createUpdaterArtifacts` de Tauri 2, format de `latest.json`, clés de plateforme `-nsis` / `-msi`, refus des versions à suffixe par WiX ; corriger la conception si besoin.
- [ ] **Step 0b :** pages de l'installateur (licence, dossier, options) : vérifier ce que Tauri 2 permet sans modèle
  personnalisé ; installer sous l'identifiant de test, décocher puis cocher chaque option, mise à jour par-dessus,
  désinstallation : aucune clé de registre ni raccourci laissé.
- [ ] **Step 1:** test `node --test scripts/release/*.test.mjs` : `bump::updates_every_version_field`, `check_versions::detects_mismatch`, `build::refuses_dirty_tree_or_missing_tag_or_key`, `upload::draft_notes_from_changelog_section`, `publish_channel::builds_updater_json_from_release_assets` (fixtures) → échouent → code → passent.
- [ ] **Step 2: Construire localement** NSIS et MSI (`pnpm tauri build`) : installer le NSIS **sous l'identifiant de test** (`--config` : `com.seoloon.absinthe.updatetest`, « Absinthe Test »), vérifier éditeur « Seoloon », menu Démarrer, désinstallation propre ; mesurer les tailles NSIS / MSI et la durée de construction du MSI (~7 700 fichiers) ; si le MSI est inutilisable, le retirer et le noter dans la conception. Mesures dans `docs/perf/phase6-installer-windows.md`.
- [ ] **Step 3:** les 4 commandes ; **Commit** `build(release): installateurs nsis par utilisateur, msi et dmg arm64/x64, flux de publication en deux temps`

### Task 12: Mises à jour de l'IDE et cohérence des modules — 6c

**Files:**
- Create: `src-tauri/src/update.rs`, `crates/lsp/src/bundled_update.rs` (comparaison livrée / mise à jour, sans Tauri), `crates/lsp/tests/bundled_update.rs`, `ui/src/settings/AboutUpdates.tsx`, `ui/src/workbench/UpdateStatus.tsx`, `docs/checklists/phase6-mise-a-jour.md`
- Modify: `src-tauri/{Cargo.toml (tauri-plugin-updater, tauri-plugin-process),tauri.conf.json (plugins.updater.pubkey, windows.installMode = "passive"),capabilities/default.json,src/lib.rs,src/quit.rs (fermeture avant installation, arrêt de tous les processus enfants),src/lsp.rs (mise de côté au premier lancement d'une version)}`, `crates/core/src/settings.rs` (canal, vérification automatique), barre d'état, palette

**Interfaces:**
```rust
pub enum ModuleDecision { KeepOverride { bundled: String, updated: String }, SetAside { bundled: String, updated: String }, Different { bundled: String, updated: String } }
pub fn compare_module_versions(bundled: &str, updated: &str) -> ModuleDecision;   // semver, puis date AAAA-MM-JJ, sinon Different (gardé, signalé)
pub fn optional_module_updates(manifest: &Manifest, installed: &[(String, String)]) -> Vec<(String, String /* installée */, String /* figée */)>;
```
- `update.rs` : `check(channel) -> Option<UpdateInfo { version, notes, size }>` (URL du canal = `ABSINTHE_UPDATE_BASE_URL` + `stable.json` / `beta.json`, passée à `updater_builder().endpoints(...)`) ; minuterie : 60 s après le démarrage puis toutes les 24 h si le réglage est actif ; `download()` avec progression (`CoreEvent::UpdateProgress`) ; installateur NSIS copié dans `<données>/updates/<version>/` + `pending-update.json` ; `install_and_restart()` par le chemin de fermeture ; au démarrage : `pending-update.json` et version courante ≠ attendue → `CoreEvent::UpdateIncomplete` (« Relancer l'installation »). Plugins vérifiés au même moment (Task 9).
- Au premier lancement d'une nouvelle version : décisions de module appliquées (`replace_module` existant pour mettre de côté), notification par module ; modules facultatifs plus anciens que la version figée → notification « Mettre à jour » (téléchargement confirmé).
- Interface : élément de barre d'état (disponible / progression / prêt), Réglages › À propos et mises à jour (version, éditeur Seoloon, canal, dernière vérification, notes en `MarkdownText` assaini, « Rechercher maintenant », « Télécharger et redémarrer », « Au prochain démarrage », réglage automatique), palette ; menus contextuels.

- [ ] **Step 1 (Review Focus 7, 8) :** tests `modules::bundled_newer_than_override_wins`, `modules::newer_override_is_kept`, `modules::date_and_semver_versions_compare`, `modules::unparsable_versions_are_kept_and_flagged`, `modules::optional_module_older_than_pinned_is_offered`, `update::pending_update_mismatch_offers_reinstall`, `update::beta_to_stable_never_downgrades`, `update::check_waits_60s_and_runs_daily` (horloge simulée) → échouent → code → passent.
- [ ] **Step 2:** plugin updater, fermeture avant installation, interface, réglages.
- [ ] **Step 3: Vérifier de bout en bout** (procédure écrite dans `docs/checklists/phase6-mise-a-jour.md`) : clé de test générée dans le dossier temporaire, identifiant de test, serveur HTTP local ; 0.6.0-test installé → mise à jour vers 0.6.1-test (un document non enregistré → confirmation ; rust-analyzer en cours → arrêté avant l'installation) ; téléchargement coupé (serveur arrêté) → « Réessayer », IDE intact ; signature falsifiée → refus ; installateur tué pendant la copie (`taskkill`) → au lancement, « Relancer l'installation » répare ; module taplo « mis à jour » en version ancienne → mis de côté avec notification ; **désinstallation de l'identifiant de test à la fin**. Captures des Réglages et de la barre d'état, clair et sombre.
- [ ] **Step 4:** les 4 commandes ; **Commit** `feat(update): mises a jour signees a deux canaux, reprise apres interruption et modules livres coherents`

### Task 13: Revue de sécurité — 6d

**Files:**
- Create: `docs/security/2026-phase6-revue.md`, `deny.toml`, tests d'attaque ajoutés près de chaque commande corrigée
- Modify: `src-tauri/build.rs` (manifeste d'application : commandes soumises à permission), `src-tauri/capabilities/*.json`, `src-tauri/tauri.conf.json` (CSP), `.github/workflows/ci.yml` (`cargo deny check`, `pnpm audit --prod`), fichiers touchés par les corrections

- [ ] **Step 1:** compétence `security-audit` sur tout le dépôt avec la liste de la conception §8 (capacités, CSP, entrées de chaque commande Tauri, injection de commandes et `.cmd`/`.bat`, HTML externe, secrets, chaîne d'approvisionnement, mises à jour et plugins, instance unique, permissions des agents) ; inventaire des commandes Tauri avec, pour chacune, les entrées et leur validation.
- [ ] **Step 2:** pour chaque constat : test qui le démontre → correction → test qui passe ; test `secrets::never_written_to_disk` (parcourt tous les fichiers écrits pendant la suite de tests à la recherche des secrets de test) ; rejouer `plugin-panel-isolation.mjs`.
- [ ] **Step 3:** rapport `docs/security/2026-phase6-revue.md` (constat, gravité, correction, commit ; risques acceptés et pourquoi, dont l'absence de signature de code et de sandbox des commandes d'agents sous Windows).
- [ ] **Step 4:** les 4 commandes + `cargo deny check` ; **Commit** `fix(security): revue de securite de la phase 6 et corrections`

### Task 14: Passe de performance — 6d

**Files:**
- Create: `docs/perf/phase6-windows.md`
- Modify: `src-tauri/src/lib.rs` (étendues `tracing` `startup::*`), `ui/src/**` (chargement différé par domaine : `import()` des panneaux Git, Agents, Docker, BDD, Plugins), fichiers des régressions trouvées, `docs/adr/0006-budgets-de-performance.md` si un budget change

- [ ] **Step 1:** mesures avant correction : budgets de l'ADR 0006 et des phases 2–5 (scripts existants), budgets de la conception §9 (10 plugins déclaratifs, plugin WASM : activation en cache et à froid, aller-retour de commande, mémoire), taille de `absinthe.exe` et de l'installateur, taille de `ui/dist` par morceau.
- [ ] **Step 2:** corrections (une par commit, mesure avant / après dans le message) ; découpage de l'interface ; moteur WASM paresseux vérifié (0 octet tant qu'aucun plugin WASM n'est actif).
- [ ] **Step 3:** `docs/perf/phase6-windows.md` + gabarit macOS (Mac 8 Go : repos avec rust-analyzer, 1 puis 3 sessions d'agents, 2 plugins WASM actifs) ; ADR 0006 complété.
- [ ] **Step 4:** les 4 commandes ; **Commit** `perf: passe de performance de la phase 6 et budgets mesures`

### Task 15: Documentation (mdBook) et ADR — 6d

**Files:**
- Create: `docs/book/{book.toml,src/SUMMARY.md,src/utilisateur/**,src/plugins/**}`, `scripts/docs/shortcuts.mjs` (page des raccourcis depuis `BINDINGS`), deux ADR « Plugins : WebAssembly, capacités, panneaux isolés » et « Distribution : installateurs, updater, canaux, clés » (numéros suivants libres)
- Modify: `src-tauri/tauri.conf.json` (ressource `docs/`), `src-tauri/src/lib.rs` (« Documentation » : `F1`, ouvre `index.html` livré dans le navigateur), `ui/src/workbench/keymap.ts`, `.github/workflows/ci.yml` (construction mdBook + vérification des liens internes ; `shortcuts.mjs --check`), `scripts/release/build.mjs` (documentation construite avant le bundle)

- [ ] **Step 1:** test `node --test scripts/docs/shortcuts.test.mjs` : `shortcuts::page_lists_every_binding_with_display` → échoue → code → passe.
- [ ] **Step 2:** guide utilisateur (installation avec SmartScreen / Gatekeeper / quarantaine, premiers pas, panneaux et écrans, éditeur et langages, Git, agents, Docker / BDD / SSH, réglages, raccourcis générés, plugins, mises à jour et canaux, diagnostic, **confidentialité** : liste exhaustive des accès réseau) ; guide des plugins (quatre tutoriels sur les exemples de la Task 10, référence du manifeste, WIT inclus par `{{#include}}`, permissions et limites, publication avec `absinthe-plugin`). Aucun autre éditeur que Seoloon nommé.
- [ ] **Step 3: Vérifier** : mdBook (binaire officiel téléchargé dans le dossier temporaire) construit sans lien cassé ; `F1` ouvre la documentation livrée dans l'instance de vérification ; taille ajoutée à l'installateur notée.
- [ ] **Step 4:** les 4 commandes ; **Commit** `docs: guide utilisateur et guide des plugins (mdbook), adr plugins et distribution`

### Task 16: Point de passage — 6d

- [ ] `docs/checklists/phase6.md` (auteur) : valider la conception et ses décisions *(choix de l'assistant)* ; **générer les vraies clés** (updater : `pnpm tauri signer generate`, index officiel : `minisign -G`), les sauvegarder (gestionnaire de mots de passe + copie hors ligne), garder la clé de l'updater sur les deux machines de build (jamais dans GitHub), remplacer les clés publiques de test (`tauri.conf.json`, `crates/plugins/keys/official-index.pub`) ; décider de l'hébergement des mises à jour si le dépôt reste privé ; créer le dépôt `seoloon/absinthe-plugins` ; première publication 0.6.0 (`release:build` + `release:upload` sous Windows puis sur le Mac, relecture du brouillon, `release:channel`) ; SmartScreen avec l'installateur téléchargé ; sur le Mac : DMG arm64 et x64, Gatekeeper, quarantaine des programmes livrés (parade de la conception §5), mise à jour 0.6.0 → 0.6.1, mesures du Mac 8 Go (gabarit de la Task 14), captures des nouveaux écrans comparées.
- [ ] Phase 7 : retirer de sa Task 1b la partie « identifiant et migration » faite ici (ligne cochée avec renvoi).
- [ ] Mise à jour de `HANDOFF.md` (pièges nouveaux : clés, identifiant de test, protocole des plugins sous WebView2) et du statut dans `README.md`.
- [ ] **Commit** `docs(phase6): liste de verification, point de passage et etat de la feuille de route`
