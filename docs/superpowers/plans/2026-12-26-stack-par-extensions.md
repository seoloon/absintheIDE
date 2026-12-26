# Stack par extensions Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Une extension de langage déclare sa stack (`[[stack]]` dans `languages.toml`) et l'analyse du projet la montre comme une stack intégrée.

**Architecture:** `absinthe-project` définit les déclarations et les détecte ; `detect()` les reçoit en argument. `absinthe-plugins` les lit, les valide et les expose dans `Merged.stacks`. L'application les passe à tous ses appels de détection.

**Tech Stack:** Rust, serde, toml, regex (déjà dans le workspace), GPUI.

**Spec:** `docs/superpowers/specs/2026-12-26-stack-par-extensions-design.md`

## Global Constraints

- Aucun code d'extension n'est exécuté pendant l'analyse ; la détection lit seulement, par `Fs`.
- `run` et `install` sont des listes d'arguments, chaque argument quoté (`shell_quote`), leur programme autorisé par `permissions.process`.
- Intégré > extension pour un `id` identique ; entre extensions, la première.
- Fichier de version de plus de 256 Ko : ignoré.
- API d'extension : `1.9.0`.
- Tout texte de l'IDE a sa clé dans `locales/en.json` **et** `locales/fr.json` (`tr!`). La doc est en anglais.
- Branche `feat/stack-extensions` (pas de commit sur `main`, pas de push). Commit signé impossible : le garder en attente, ne jamais contourner.
- Avant tout `cargo` : `export CARGO_TARGET_DIR=/d/DEV/_build/absinthe CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_INCREMENTAL=0`.

## Review Focus

- Regex invalide dans une déclaration : entrée refusée et signalée, jamais de panique (test tâche 2).
- Repères présents seulement dans `node_modules` / `vendor` : pas de stack (test tâche 1).
- Fichier de version absent, ou regex sans groupe : stack sans version (tests tâches 1 et 2).
- Argument avec `;` ou `$(…)` : un seul mot quoté ; avec un caractère de contrôle : script non proposé, avertissement (test tâche 1).
- Extension désactivée ou désinstallée, fenêtre ouverte : sa stack disparaît sans redémarrage (vérification manuelle tâche 3).

---

### Task 1: Détection (`absinthe-project`)

**Files:**
- Create: `crates/project/src/detect/stack.rs`
- Modify: `crates/project/src/detect/mod.rs`, `detect/{cargo,node,python}.rs` (littéraux `PackageManager`), `crates/project/src/deps/mod.rs`, `crates/project/Cargo.toml` (`regex = "1.13.2"`)
- Modify (compilation seulement, `&[]`) : `crates/app/src/{home.rs,shell.rs,palette.rs}`

**Interfaces — Produces:**
```rust
// detect::stack — tous Deserialize, Serialize, Clone, Debug, PartialEq ; `deny_unknown_fields` ; les listes ont `default`
pub struct StackDecl { pub id: String, pub label: String, pub color: Option<String>, pub files: Vec<String>,
    pub version: Vec<VersionDecl>, pub package_manager: Vec<ManagerDecl>, pub script: Vec<ScriptDecl>, pub tool: Vec<ToolDeclared> }
pub struct VersionDecl { pub file: String, pub regex: String }
pub struct ManagerDecl { pub name: String, pub files: Vec<String>, pub lockfiles: Vec<String> }
pub struct ScriptDecl { pub when: String, pub run: Vec<String> }
pub struct ToolDeclared { pub program: String, pub label: Option<String>, pub install: BTreeMap<String, Vec<String>> } // windows|macos|linux
/// Un changement de `path` peut-il changer ce que `decls` trouve ?
pub fn concerns(decls: &[StackDecl], profile: &ProjectProfile, path: &Path) -> bool;

// detect
pub async fn detect(fs: &dyn Fs, root: &Path, stacks: &[StackDecl]) -> ProjectProfile;
pub struct Tech { .., pub color: Option<String> }
pub struct PackageManager { pub kind: PmKind, pub name: String, pub dir: String, pub lockfile: Option<String> }
impl PackageManager { pub fn new(kind: PmKind, dir: String, lockfile: Option<String>) -> Self } // name = kind.name()
PmKind::Other      // gestionnaire d'une extension : seul `name` le nomme
ScriptSource::Stack // id : `stack:<stack id>:<dir>:<index>`
```

- [ ] **Step 1: Tests qui échouent** (dans `stack.rs`, projet écrit dans un `tempfile::tempdir()`, déclaration `lua` = l'exemple de la spec avec `run = ["lua", "main.lua"]`)
  - `lua_project` : avec `main.lua`, `.lua-version` = `5.4\n`, `app/x.rockspec`, `app/luarocks.lock` → tech `("lua", Some("5.4"))` ; gestionnaire `name "luarocks"`, `kind Other`, `dir "app"`, `lockfile Some("luarocks.lock")` ; script `command "lua main.lua"`, `label "lua main.lua"`, `cwd ""`, `source Stack`, `id "stack:lua::0"` ; outil `luarocks` avec `install` = les arguments de l'OS courant joints par des espaces, `None` sinon.
  - `dependencies_are_not_markers` : `.lua` seulement dans `node_modules/` et `vendor/` → `technologies`, `scripts`, `package_managers`, `recommended_tools` vides (les outils et scripts ne viennent que d'une stack détectée).
  - `no_version` : sans `.lua-version`, puis avec un contenu qui ne correspond pas → `version None`.
  - `builtin_wins_and_first_wins` : une déclaration `id "rust"` sur un projet Cargo n'ajoute rien (ni scripts ni outils) ; deux `lua` → un seul jeu.
  - `arguments_are_one_word` : `run = ["lua", "x; calc"]` → `command == format!("lua {}", shell_quote("x; calc")?)` ; `run = ["lua", "a\nb"]` → aucun script, un avertissement.
  - `concerns_paths` : `.lua-version` → vrai ; `a.lua` → vrai si `lua` absent du profil, faux s'il y est ; `a.rs` → faux.
- [ ] **Step 2:** `cargo test -p absinthe-project stack` → échec de compilation.
- [ ] **Step 3: Implémenter.** Un motif est un nom exact ou `*.ext` sur les entrées non-dossiers de `Scan.dirs`. `detect` traite les stacks après les détecteurs intégrés et avant le tri (rang 4). `version.file` et `lockfiles` sont des noms exacts (`version` à la racine, `lockfiles` dans le dossier du gestionnaire) ; `script.when` suit les motifs, un script par dossier trouvé. Ligne de commande : `run[0]` tel quel (validé en tâche 2), puis `word()` sur chaque argument. `present` = `on_path(program)`. `deps::list` ignore `Other` (déjà le bras `_`).
- [ ] **Step 4:** `cargo test -p absinthe-project` puis `cargo build -p absinthe-app` → verts. Les tests existants passent avec `&[]` et `PackageManager::new`.
- [ ] **Step 5: Commit** `feat(project): détecter les stacks déclarées`

### Task 2: Contribution d'extension (`absinthe-plugins`)

**Files:**
- Modify: `crates/plugins/src/contributions.rs`, `crates/plugins/src/manifest.rs:12` (`1, 9, 0`), `crates/plugins/Cargo.toml` (`absinthe-project = { path = "../project" }`), `locales/en.json`, `locales/fr.json`
- Test: `crates/plugins/tests/contributions.rs`

**Interfaces — Consumes:** `absinthe_project::detect::stack::StackDecl`. **Produces:** `Merged.stacks: Vec<StackDecl>`.

- [ ] **Step 1: Tests qui échouent**
  - `a_stack_is_merged` : un `[[stack]]` valide avec `permissions.process=["lua","brew"]` → `merged.stacks.len() == 1`, aucun problème.
  - `a_stack_command_needs_its_program` : `run = ["evil"]` et `install = { macos = ["curl", "x"] }` → la stack reste, le script et `install.macos` sont retirés, un problème nomme `evil` et un autre `curl`. `run = []` et `run = ["/bin/lua"]` : retirés aussi (`process` n'accepte que des noms).
  - `a_bad_stack_is_refused` : regex `"("`, regex sans groupe, `id = "Lua!"` (pas `is_name`), `color = "red;}"`, motif `"../x"` → chaque entrée fautive retirée avec un problème, pas de panique.
  - `the_first_stack_wins` : deux extensions avec `lua` → un seul, un problème chez la seconde.
- [ ] **Step 2:** `cargo test -p absinthe-plugins --test contributions` → échec.
- [ ] **Step 3: Implémenter** `fn stacks(m: &Manifest, text: &str, seen: &mut BTreeSet<String>) -> (Vec<StackDecl>, Vec<String>)`, appelé dans `merge` après `check_languages`. Chaque élément de `stack` est désérialisé seul (une erreur ne perd que lui). Regex ou fichier de version fautif : la ligne `version` part. `color` passe par `COLOR`. Motif : ni `/` ni `\`, et `*` seulement en tête sous la forme `*.ext`. `program` d'un outil : mêmes caractères que `permissions.process`. Clés `rs.plugins.contributions.stack_invalid` (`id`, `error`), `stack_command_refused` (`command`), `stack_already_provided` (`id`).
- [ ] **Step 4:** `cargo test -p absinthe-plugins` et `cargo test -p absinthe-i18n` → verts.
- [ ] **Step 5: Commit** `feat(plugins): contribution [[stack]], API 1.9`

### Task 3: Application

**Files:**
- Modify: `crates/app/src/shell.rs` (~850, ~1022), `home.rs` (130, 159, 529), `workbench.rs` (`files_changed`, rendu), `explorer.rs` (641, 798-829), `palette.rs` (136, 412)

**Interfaces — Consumes:** `detect(.., stacks)`, `stack::concerns`, `Shell::plugins_merged(Some(root)).stacks`.
**Produces:** `Shell::detect_profile(self: &Arc<Shell>, root: PathBuf) -> impl Future<Output = ProjectProfile> + Send`, seul point d'appel de `detect` dans l'application.

- [ ] **Step 1: Test qui échoue** dans `shell/plugins.rs`, à côté des tests de `register_servers` : une extension installée avec un `[[stack]]` → `detect_profile` sur un dossier contenant `a.lua` liste `lua` ; désactivée pour ce projet → ne la liste plus.
- [ ] **Step 2:** `cargo test -p absinthe-app detect_profile` → échec.
- [ ] **Step 3: Implémenter**
  - `detect_profile`, puis les quatre appels l'utilisent.
  - `files_changed` : redétecter si `is_manifest(p) || stack::concerns(..)`. La liste des dépendances (`is_dep_file`) ne change pas.
  - `Workbench` garde la `plugins_generation()` de sa dernière détection et redétecte au rendu quand elle change.
  - Affichage : `name` à la place de `kind.name()` (puces comprises) ; `Tech.color` (hex) avant la couleur par défaut ; palette : `ScriptSource::Stack` au rang 5, outil affiché = le `<stack id>` de l'`id` du script.
- [ ] **Step 4:** `cargo test -p absinthe-app` et `cargo clippy --workspace --all-targets -- -D warnings` → verts.
- [ ] **Step 5: Vérification manuelle** à 1440×900 : extension d'exemple installée, projet Lua → « Lua » dans les récents, la carte, les puces ; script lancé depuis le menu ; extension désactivée → tout disparaît sans redémarrer.
- [ ] **Step 6: Commit** `feat(app): la stack des extensions dans l'accueil et l'explorateur`

### Task 4: Exemple Lua et documentation

**Files:**
- Modify: `examples/plugins/lua-language/{languages.toml,absinthe-plugin.toml}`, `docs/book/src/plugins-write.md`
- Test: `crates/plugins/tests/examples.rs`

- [ ] **Step 1: Test qui échoue** : `merged.stacks` des exemples contient `lua`, et `merged.problems` reste vide (déjà asserté).
- [ ] **Step 2: Implémenter.** La stack de la spec, sans `color`, `install = { macos = ["brew", "install", "luarocks"] }` ; `version = "1.3.0"`, `api = "^1.9"`, `process = ["lua", "brew"]`. Doc : une entrée `[[stack]]` sous « Languages » avec tous les champs et les règles de la spec ; préciser que la phrase « an `install` command is ignored » vise les `[[server]]`, l'installation d'un outil de stack étant affichée puis confirmée.
- [ ] **Step 3:** `cargo test -p absinthe-plugins --test examples` → vert.
- [ ] **Step 4: Commit** `docs(plugins): stack Lua et [[stack]]`
