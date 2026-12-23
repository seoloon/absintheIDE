# Extensions, étape 5 : outils de langage et programmes compagnons — plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Une extension déclare des outils (téléchargés ou livrés dans son paquet). L'utilisateur accepte leur installation, les voit dans Réglages › Modules, et ses serveurs, débogueurs et processus les lancent.

**Architecture:** La partie sans interface (déclaration, vérification, décompression, chemin du programme) est dans `crates/plugins/src/tools.rs`. L'app télécharge et demande l'accord. Un `[[server]]` ou `[[debugger]]` qui vise un outil reçoit la commande `tool:<extension>/<outil>`, résolue au lancement.

**Tech Stack:** Rust, `zip`, `tar` + `flate2` (déjà dans le workspace, via `crates/app`), `sha2`, `reqwest`, WIT `absinthe:plugin@1.2.0`.

**Spec:** `docs/superpowers/specs/2026-12-16-extensions-acces-design.md`, § 8 (et § 1, § 2, § 4 b).

## Global Constraints

- Textes en anglais et en français (`locales/en.json`, `locales/fr.json`, `tr!`). Guide en anglais. Logs non traduits.
- URL en HTTPS seulement (redirections comprises), SHA-256 vérifié avant toute décompression.
- Dossier d'un outil installé : `<données>/servers/plugins/<extension>/<outil>/`, avec un fichier `version`.
- Autorisation `tools` (ou `full`) pour installer comme pour lancer. Elle revient à exécuter du code natif non isolé : son texte le dit.
- Mode restreint : ni installation, ni lancement.
- Accord demandé avant chaque téléchargement (« L'extension X veut installer <outil> <version> (N Mo) depuis <hôte> — Installer / Refuser »). Refusé : redemandé seulement à une action de l'utilisateur.
- Un outil `path` (dans le paquet) ne télécharge rien : pas de carte.
- `absinthe:plugin@1.2.0` n'est pas publié : les fonctions s'y ajoutent.
- Builds : `CARGO_TARGET_DIR=D:/DEV/_build/absinthe CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0`. Après un build des exemples, `git checkout -- examples/plugins/notes-panel/Cargo.lock`.

## Review Focus

- **Archive hostile** (`../`, chemin absolu, lien symbolique, taille décompressée énorme) : refusée, rien ne reste sur le disque (tâche 2).
- **Téléchargement coupé ou faux** (hash différent, plus gros que `size`) : erreur, l'ancienne version reste utilisable (tâche 2).
- **Mise à jour d'un outil pendant que son serveur tourne** (fichiers verrouillés sous Windows) : l'ancien dossier est mis de côté comme un module, le serveur redémarre (tâche 4).
- **Extension désinstallée, désactivée ou autorisation `tools` retirée** : ses serveurs et processus issus d'outils s'arrêtent et ne repartent pas (tâche 5).
- **Deux fenêtres ont besoin du même outil :** une seule carte, un seul téléchargement (tâche 4).

---

### Task 1: Déclaration et autorisation

**Files:** Modify `crates/plugins/src/manifest.rs`, `crates/app/src/plugins.rs` (`permission_text`), `locales/*.json`. Test `crates/plugins/tests/manifest.rs`.

**Interfaces — Produces:**
```rust
pub struct ToolDecl { pub id: String, pub version: String,
    #[serde(flatten)] pub platforms: BTreeMap<String, ToolSource> }  // Manifest.tools, clé [[tool]]
pub struct ToolSource { pub url: Option<String>, pub sha256: Option<String>, pub size: Option<u64>,
    pub path: Option<String>, pub program: Option<String> }
pub fn platform() -> &'static str; // windows-x64, macos-arm64, macos-x64, linux-x64, linux-arm64
Permissions.tools: bool; Permissions::allows_tools()
```
Refusés : id non `is_name` ou en double ; version vide ou hors `[A-Za-z0-9.+-]` ; plateforme inconnue ; ni `url` ni `path`, ou les deux ; `url` sans `https://`, `sha256` (64 hex), `size` (≤ 500 Mio) ou `program` ; `path`/`program` hors `is_inside` ; `[[tool]]` sans `tools` ni `full`.

Texte `permissionText.install_and_run_its_tools` : « Download, install and run the tools it declares, not isolated » / « Télécharger, installer et lancer les outils qu'elle déclare, sans isolation ».

- [ ] **Step 1:** Tests `a_tool_is_checked` (un cas valide, puis chaque refus ci-dessus) et `tools_is_listed_and_kept`.
- [ ] **Step 2:** `cargo test -p absinthe-plugins --test manifest` → FAIL.
- [ ] **Step 3:** Implémenter.
- [ ] **Step 4:** Même commande, puis `cargo test -p absinthe-i18n` → PASS.
- [ ] **Step 5:** Commit `feat(plugins): outils declares et leur autorisation`.

### Task 2: Installer, retrouver, retirer

**Files:** Create `crates/plugins/src/tools.rs`, `crates/plugins/tests/tools.rs`. Modify `lib.rs`, `store.rs` (`uninstall`), `Cargo.toml` (`tar`, `flate2`).

**Interfaces — Produces:**
```rust
pub struct Tools { root: PathBuf }  // <données>/servers/plugins
impl Tools {
  pub fn dir(&self, plugin: &str, tool: &str) -> PathBuf;
  /// Programme prêt à lancer pour cette plateforme : installé à la version déclarée, ou dans le paquet.
  pub fn program(&self, plugin: &str, package: &Path, decl: &ToolDecl) -> Option<PathBuf>;
  pub fn install(&self, plugin: &str, decl: &ToolDecl, archive: &[u8]) -> Result<PathBuf, String>;
  pub fn remove(&self, plugin: &str, tool: &str) -> Result<(), String>;
}
```
`install` : hash (`index::check`), décompression dans un dossier temporaire voisin (zip par `store::extract`, tar.gz avec les mêmes refus et `LIMITS`, format reconnu aux premiers octets), `program` présent, bit exécutable sous Unix, puis renommage à la place de l'ancien (mis en `.ancien-`). `program` d'un outil `path` : resté dans le paquet après `canonicalize`, bit exécutable posé.

- [ ] **Step 1:** Tests : zip et tar.gz installés et retrouvés ; hash faux, `../x`, lien symbolique, programme absent → erreur et ancienne version intacte ; version déclarée différente → `program` rend `None` ; `Store::uninstall` retire `<servers>/plugins/<id>`.
- [ ] **Step 2:** `cargo test -p absinthe-plugins --test tools` → FAIL.
- [ ] **Step 3:** Implémenter.
- [ ] **Step 4:** → PASS.
- [ ] **Step 5:** Commit `feat(plugins): installation verifiee des outils`.

### Task 3: `tool-path`, `install-tool`, lancer un outil

**Files:** Modify le WIT, `host.rs`, la fixture, `tests/host.rs`.

**Interfaces — Produces:**
```wit
tool-path: func(id: string) -> option<string>;          // 1.2
install-tool: func(id: string) -> result<_, error>;     // 1.2, tools
```
```rust
// trait Host (défauts : indisponible)
fn tool_program(&self, plugin: &str, id: &str) -> Option<PathBuf>;
fn install_tool(&self, plugin: &str, id: &str, asked: bool) -> Result<(), String>;
```
Dans `run`, `spawn` et `terminal-open`, un `program` égal à l'id d'un outil déclaré désigne l'outil (avant le `PATH`) : `need(allows_tools, "tools")`, mode restreint inchangé, `env` toujours réservé à `full`. `install-tool` compte comme `waiting`.

- [ ] **Step 1:** Tests : sans `tools` → `Denied("tools")` ; projet non approuvé → refus ; outil non installé → `Failed` ; installé → lancé ; `install-tool` passe `asked` faux depuis un timer.
- [ ] **Step 2:** `cargo test -p absinthe-plugins --test host` → FAIL.
- [ ] **Step 3:** Implémenter.
- [ ] **Step 4:** → PASS.
- [ ] **Step 5:** Commit `feat(plugins): tool-path, install-tool, outils lances`.

### Task 4: Carte d'accord et téléchargement

**Files:** Create `crates/app/src/shell/tools.rs`. Modify `shell/plugins.rs` (`Action::InstallTool`, `AppHost`), `workbench/plugins.rs`, `locales/*.json`.

**Interfaces — Produces:** `Shell::need_tool(&self, plugin, id, asked) -> Result<(), String>` (bloquant) : déjà installé → `Ok` ; refusé et `!asked` → erreur sans carte ; une installation en cours est attendue, pas doublée ; sinon carte, téléchargement (HTTPS, arrêt au-delà de `size`), `Tools::install`, redémarrage des serveurs qui l'utilisent. Refus gardés en mémoire, effacés par `asked`.

- [ ] **Step 1:** Tests de la décision (carte injectée) : refus puis `asked=false` → pas de seconde carte ; `asked=true` → carte ; deux appels simultanés → une carte.
- [ ] **Step 2:** `cargo test -p absinthe-app -- tools::` → FAIL.
- [ ] **Step 3:** Implémenter.
- [ ] **Step 4:** → PASS.
- [ ] **Step 5:** Commit `feat(plugins): accord et telechargement des outils`.

### Task 5: Serveurs et débogueurs sur un outil

**Files:** Modify `crates/plugins/src/contributions.rs`, `crates/app/src/shell.rs` (`HostLauncher`), `shell/plugins.rs` (`plugin_debuggers`), `shell/debug.rs`.

**Interfaces :** `check_languages` remplace `tool = "<id>"` par `command = "tool:<extension>/<id>"` si `allows_tools` et l'outil est déclaré, sinon écarte l'entrée avec un problème. Une `command` écrite `tool:…` par l'extension est refusée. Au lancement, l'app résout ce préfixe par `Tools::program` (autorisation relue à ce moment) ; absent → `need_tool(.., false)` hors du fil appelant, puis redémarrage.

- [ ] **Step 1:** Tests : `a_server_on_a_tool_is_kept`, `without_tools_it_is_refused`, `a_written_tool_command_is_refused` (`contributions`) ; app : autorisation retirée → pas de lancement.
- [ ] **Step 2:** `cargo test -p absinthe-plugins -p absinthe-app` → FAIL.
- [ ] **Step 3:** Implémenter.
- [ ] **Step 4:** → PASS.
- [ ] **Step 5:** Commit `feat(plugins): serveurs et debogueurs d'un outil`.

### Task 6: Réglages › Modules

**Files:** Modify `crates/app/src/shell.rs` (`modules`, `change_module`, `reset_module`), `settings/modules.rs`, `locales/*.json`.

**Interfaces :** un outil téléchargé est un `Module` d'id `plugins/<extension>/<outil>`, `shipped: false`, `Missing` ou `Updated`. « Installer » et « Mettre à jour » passent par `need_tool(.., true)` ; « Désinstaller » par `Tools::remove`. Libellé « Réinstaller » au lieu de « Réinstaller la version de l'IDE ». Les outils `path` ne sont pas listés.

- [ ] **Step 1:** Test : la liste contient l'outil d'une extension active, absent puis installé ; désinstaller le remet à absent.
- [ ] **Step 2:** `cargo test -p absinthe-app` → FAIL.
- [ ] **Step 3:** Implémenter.
- [ ] **Step 4:** → PASS. Vérifier l'onglet dans l'app avec `scripts/test/driver.ps1` (`ABSINTHE_DATA_DIR` jetable).
- [ ] **Step 5:** Commit `feat(plugins): outils d'extension dans Modules`.

### Task 7: Exemple et guide

**Files:** `examples/plugins/lua-language`, `docs/book/src/plugins-write.md`, `plugins-use.md`.

L'exemple déclare `lua-language-server` en `[[tool]]` (URL de la release GitHub officielle ; SHA-256 et `size` calculés sur les fichiers téléchargés) pour windows-x64 et macos-arm64, et son `[[server]]` passe à `tool =`.

- [ ] **Step 1:** Écrire l'exemple et le guide.
- [ ] **Step 2:** Installer l'exemple dans l'app, ouvrir un `.lua` : carte, installation, serveur prêt.
- [ ] **Step 3:** `cargo test --workspace` → PASS.
- [ ] **Step 4:** Commit `docs(plugins): outils de langage`.
