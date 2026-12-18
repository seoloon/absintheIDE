# Extensions, étape 4 : éditeur et IDE — plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Une extension ouvre un fichier à une position, signale des problèmes dans l'onglet Problèmes, montre des éléments dans la barre d'état, pose une question ou demande un texte, a ses propres réglages sur sa page, lance le git d'Absinthe et écrit dans un terminal qu'elle a ouvert. Chacune de ces portes est derrière une autorisation que l'utilisateur a cochée.

**Architecture:** Même chemin que les appels existants. Le WIT `host` gagne des fonctions 1.2, et `host.rs` vérifie l'autorisation puis appelle le trait `Host`. `AppHost` envoie une `Action` à une fenêtre (ouvrir, demander) ou tient l'état du projet dans `Shell`.
- Les éléments de barre d'état sont tenus par projet et visibles dans toutes ses fenêtres. Les diagnostics passent par `Lsp::publish_diagnostics`, comme ceux de Cargo.
- Les deux s'effacent quand l'instance s'arrête, à un seul endroit : là où une instance quitte `loaded`.
- Les réglages sont déclarés dans le manifeste. Leurs valeurs sont gardées dans l'état d'installation du `Store` et lues par `setting-get`.
- `git` réutilise l'exécution de `run` avec le programme git qu'Absinthe a trouvé.

**Tech Stack:** Rust, wasmtime 51 component model, GPUI (`ui::dialog::{confirm, prompt}`, `menu::dropdown`, `switch`), `absinthe_lsp`, `absinthe_git::locate`, `absinthe_core::terminal`.

**Spec:** `docs/superpowers/specs/2026-12-16-extensions-acces-design.md`. Ce plan couvre le § 7, sauf les événements et les minuteries (faits à l'étape 2), et les autorisations du § 2 qui l'ouvrent : `editor`, `diagnostics`, `status-bar`, `git`, `terminal`.

## Global Constraints

- **Textes :** en anglais et en français (`locales/*.json`, `tr!`), jamais dans un `const`. Nouvelles clés : `rs.plugins.host.<clé>`, `rs.app.plugins.<clé>`, `permissionText.<clé>`. Le guide `docs/book` est en anglais. Les logs ne sont pas traduits.
- **Autorisations** (§ 2) :
  - `editor` : « décorer, ouvrir des fichiers, lire la sélection et l'éditeur actif » ;
  - `diagnostics` : publier des erreurs ;
  - `status-bar` ;
  - `git` : « le git d'Absinthe, arguments libres : présenté comme « lancer git, non isolé », comme un `process`, et soumis au mode restreint » ;
  - `terminal` : « écrire dans un terminal qu'elle a ouvert » ;
  - `full` couvre tout.
- **« Décorer »** (§ 2, `editor`) n'a aucune fonction nommée au § 7 : ce plan n'en ajoute pas.
- **Mode restreint :** rien n'est lancé (`git`, terminaux). Les diagnostics, la barre d'état, les questions, les réglages et l'ouverture de fichiers restent permis.
- **Durée de vie** (§ 3) : les éléments de barre d'état d'une extension appartiennent au projet, sont visibles dans toutes ses fenêtres et s'arrêtent avec l'instance. Ses diagnostics aussi.
- **Réglages :** `[[setting]]` dans le manifeste, avec `id`, `type` = bool|string|number|choice, `default` et les libellés en/fr. Ils sont affichés sur la page de l'extension et lus par `setting-get(id)`.
- **Compatibilité :** le WIT reste `absinthe:plugin@1.2.0`, qui n'est pas publié (`git tag --contains fe83ab0` est vide). Les composants 1.0, et ceux des étapes 2 et 3, se chargent et marchent comme avant. Les signatures 1.0 (`open-terminal`…) ne changent pas.
- **Limites :**
  - 8 éléments de barre d'état par extension et par projet ; un texte au-delà de 64 caractères est coupé avec `…` ;
  - 1000 diagnostics par appel ;
  - 16 terminaux par instance ;
  - `ask` : 1 ou 2 boutons, plus Annuler ;
  - `git` : délai `timeout-ms` (600 s au plus) et sortie de 1 Mio, comme `run`.
- **Builds :** `CARGO_TARGET_DIR=D:/DEV/_build/absinthe CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0`. Après un build des exemples, faire `git checkout -- examples/plugins/notes-panel/Cargo.lock`.

## Review Focus

- **Chemins hors projet :** `open-file("../x")`, `publish-diagnostics("C:/Windows/x")`, `open-file(".git/config")`. Les deux premiers sont refusés. Le troisième s'ouvre : c'est de la lecture, sans risque (test tâche 2).
- **Commande d'un élément de barre d'état** qui n'appartient pas à l'extension (`autre.extension.cmd`, une commande d'Absinthe) : refusé. Un clic ne lance jamais la commande d'un autre (test tâche 3).
- **Rechargement d'une extension :** ses anciens diagnostics et éléments disparaissent, et ceux de la nouvelle instance restent, même si l'ancienne finit un appel après (test tâche 3).
- **`terminal-send` vers un terminal que l'utilisateur a fermé, ou ouvert par une autre extension :** une erreur, jamais l'écriture dans un autre terminal (test tâche 4).
- **Réglage qu'une mise à jour retire ou dont elle change le type :** `setting-get` rend le défaut du nouveau manifeste, jamais une valeur d'un autre type. Un réglage `choice` dont la valeur gardée n'est plus parmi les choix rend le défaut (test tâche 1).

---

### Task 1: Autorisations, réglages déclarés, valeurs gardées

**Files:**
- Modify: `crates/plugins/src/manifest.rs`, `crates/plugins/src/store.rs`, `crates/plugins/src/host.rs` (`active_document`, `selection`), `crates/app/src/plugins.rs` (`permission_text`), `locales/en.json`, `locales/fr.json`
- Test: `crates/plugins/tests/manifest.rs`, `crates/plugins/tests/store.rs`, `crates/plugins/tests/host.rs`, `crates/app/src/plugins.rs` (tests)

**Interfaces:**
- Produces (`manifest`) :
  - `Permissions` gagne `editor`, `diagnostics`, `git`, `terminal: bool` et `status_bar: bool` (`#[serde(rename = "status-bar")]`). `list()` les écrit sous leur nom (`"status-bar"`), après `secrets`, et `only()` les garde.
  - Nouvelles fonctions `allows_editor()`, `allows_diagnostics()`, `allows_status_bar()`, `allows_git()` et `allows_terminal()`, chacune = `full ||` le champ.
  - `allows_documents("read")` reste ; `active-document` et `selection` acceptent aussi `editor`.
- Produces (`manifest`) : `Manifest.settings: Vec<SettingDecl>` (clé TOML `[[setting]]`) :
  ```rust
  pub struct SettingDecl { pub id: String, #[serde(rename = "type")] pub kind: SettingKind, pub default: toml::Value,
      pub title: String, pub title_fr: Option<String>, pub description: Option<String>, pub description_fr: Option<String>,
      pub choices: Vec<String> }
  pub enum SettingKind { Bool, String, Number, Choice } // serde lowercase
  ```
  - La validation refuse : un `id` vide ou en double, un `default` qui n'est pas du type, un `choice` sans `choices`, et un `default` absent des `choices`.
  - `pub fn setting_value(&self, stored: &BTreeMap<String, String>, id: &str) -> Option<String>` rend `None` si l'id n'est pas déclaré. Sinon elle rend la valeur gardée si elle se lit dans le type (`true`/`false`, un `f64` fini, un des `choices`, une chaîne), et le défaut écrit en texte dans le cas contraire.
- Produces (`store`) : `State.settings: BTreeMap<String, String>` est gardé à travers les mises à jour, et `Installed.settings` est public. `pub fn set_setting(&self, id: &str, key: &str, value: Option<String>) -> Result<(), String>` (`None` efface).
- Textes :

  | Clé | Anglais | Français |
  |---|---|---|
  | `permissionText.open_files_in_the_editor` | « Open files in the editor and read the active file and selection » | « Ouvrir des fichiers dans l'éditeur et lire le fichier actif et la sélection » |
  | `permissionText.show_problems_in_your_files` | « Show problems in your files » | « Signaler des problèmes dans vos fichiers » |
  | `permissionText.show_items_in_the_status_bar` | « Show items in the status bar » | « Afficher des éléments dans la barre d'état » |
  | `permissionText.run_git_not_isolated` | « Run git, not isolated: it can change your repositories and run their hooks » | « Lancer git, non isolé : il peut modifier vos dépôts et lancer leurs hooks » |
  | `permissionText.type_in_its_terminals` | « Type in the terminals it opened » | « Écrire dans les terminaux qu'elle a ouverts » |

- [ ] **Step 1: Tests**
  - `manifest.rs` :
    - `editor_permissions_are_listed_and_kept` : avec `editor`, `diagnostics`, `status-bar`, `git` et `terminal` à `true`, `list()` contient les cinq noms, et `only({"git"})` ne garde que `git`.
    - `settings_are_checked` : un bool à défaut `"x"`, un choice au défaut hors des `choices` et deux ids identiques sont refusés ; un manifeste avec les quatre types se valide.
  - `store.rs` :
    - `a_setting_survives_an_update` : après `set_setting("p","port",Some("8080"))` puis une mise à jour du paquet, `Installed.settings["port"] == "8080"`.
    - `setting_value_falls_back_to_the_default` : la valeur `"abc"` pour un `number` à défaut 3 donne `"3"` ; un choice gardé `"old"` hors des choix donne le défaut ; un id inconnu donne `None`.
  - `host.rs` : `editor_reads_the_active_document`. Avec `editor` seul, `active-document` et `selection` ne sont pas `Denied`. Sans `editor` ni `documents:read`, ils le restent.
  - `app` : `editor_permissions_have_their_own_words`. Les cinq textes diffèrent deux à deux et aucun n'est la permission brute.
- [ ] **Step 2: Lancer** `cargo test -p absinthe-plugins --test manifest --test store`, puis `cargo test -p absinthe-app -- plugins::`.
  - Expected : FAIL (champs et fonctions inexistants).
- [ ] **Step 3: Implémenter** selon les Interfaces. Les clés restent triées dans les deux `locales/*.json`.
- [ ] **Step 4: Lancer** les mêmes commandes, puis `cargo test -p absinthe-i18n`.
  - Expected : PASS.
- [ ] **Step 5: Commit** `feat(plugins): autorisations editeur et reglages declares`

### Task 2: Ouvrir un fichier, demander, lire ses réglages

**Files:**
- Modify: `crates/plugins/wit/absinthe-plugin.wit`, `crates/plugins/src/host.rs`, `crates/plugins/tests/fixture/src/lib.rs`, `crates/app/src/shell/plugins.rs` (`Action`, `AppHost`), `crates/app/src/workbench/plugins.rs` (`on_plugin_action`), `locales/*.json`
- Test: `crates/plugins/tests/host.rs`

**Interfaces:**
- Consumes : `Permissions::allows_editor`, `Manifest::setting_value`, `Installed.settings` (tâche 1).
- Produces (WIT, dans `host`, chacune annotée `1.2.`) :
  ```wit
  open-file: func(path: string, line: u32, character: u32) -> result<_, error>;   // editor ; 0-based
  ask: func(message: string, buttons: list<string>) -> result<option<u32>, error>; // toujours permis
  prompt: func(title: string, placeholder: string, value: string) -> option<string>; // toujours permis
  setting-get: func(id: string) -> option<string>;                                  // toujours permis
  ```
- Produces (trait `Host`, défauts = indisponible) :
  - `fn open_file(&self, plugin: &str, path: &Path, line: u32, character: u32) -> Result<(), String>`, où `path` est absolu et dans le projet ;
  - `fn ask(&self, plugin: &str, message: &str, buttons: &[String]) -> Option<u32>` ;
  - `fn prompt(&self, plugin: &str, title: &str, placeholder: &str, value: &str) -> Option<String>` ;
  - `fn setting(&self, plugin: &str, id: &str) -> Option<String>`.
- Règles côté hôte :
  - **`open-file`** : `need(allows_editor, "editor")`. Le chemin est relatif et passe `is_inside`, sinon `deny(path_outside_the_project)`. Le fichier doit exister, sinon `failed(rs.plugins.host.no_such_file)`.
  - **`ask`** : `buttons.len() > 2` donne `failed(rs.plugins.host.two_buttons_at_most)`. `[]` montre un seul bouton OK. L'attente compte comme `waiting`, comme `pick`.
- Côté app :
  - `Action::Open { path, line, character }` appelle `Workbench::open(path, Some((line, character)))`.
  - `Action::Ask { plugin, message, buttons, answer: SyncSender<Option<u32>> }` affiche `dialog::confirm` avec le titre = nom de l'extension, le corps = `message`, `confirm_label` = le premier bouton et `alt_label` = le second ; `Yes` donne 0, `Alt` donne 1, `No` donne `None`.
  - `Action::Prompt { plugin, title, placeholder, value, answer }` affiche `dialog::prompt` avec le titre `« {title} · {plugin} »`.
  - Ces attentes durent 300 s au plus, comme `pick`. `AppHost::setting` lit `plugin_store().list()` et appelle `setting_value`.
- La fixture gagne les commandes `open <path> <line> <col>`, `ask <b1,b2,…>` (la réponse en texte) et `setting <id>`. Le `Fake` enregistre `opened` et répond à `ask` et `setting`.

- [ ] **Step 1: Tests** (`host.rs`)
  - `open_file_needs_editor_and_stays_in_the_project` :
    - sans `editor`, la réponse est `Denied("editor")` ;
    - avec `editor`, `src/a.rs 3 4` donne `opened == [(root/src/a.rs, 3, 4)]` ;
    - `../x` est `Denied`, et un fichier absent est `Failed`.
  - `ask_takes_one_or_two_buttons` : 3 boutons donnent une erreur ; 2 boutons rendent la réponse du `Fake`.
  - `a_plugin_reads_its_own_settings` : le `Fake` rend `"8080"` pour `(plugin, "port")` ; l'id `inconnu` donne `None`.
- [ ] **Step 2: Lancer** `cargo test -p absinthe-plugins --test host`.
  - Expected : FAIL à la compilation de la fixture (fonctions WIT absentes), puis à l'assertion.
- [ ] **Step 3: Implémenter** l'hôte, puis les trois `Action` et `AppHost`. Ajouter la clé `rs.app.plugins.ok` si aucune clé « OK » n'existe.
- [ ] **Step 4: Lancer** `cargo test -p absinthe-plugins` et `cargo test -p absinthe-app`.
  - Expected : PASS. `cargo clippy -p absinthe-plugins --tests` ne donne aucun avertissement.
- [ ] **Step 5: Commit** `feat(plugins): ouvrir un fichier, demander, lire ses reglages`

### Task 3: Barre d'état et diagnostics

**Files:**
- Modify: le WIT, `host.rs`, la fixture, `crates/app/src/shell/plugins.rs` (l'état par projet, l'effacement), `crates/app/src/workbench/chrome.rs` (`status_bar`), `crates/app/src/workbench/plugins.rs`, `locales/*.json`
- Test: `crates/plugins/tests/host.rs`, `crates/app/src/shell/plugins.rs` (tests)

**Interfaces:**
- Produces (WIT) :
  ```wit
  enum severity { error, warning, information, hint }
  record diagnostic { start-line: u32, start-character: u32, end-line: u32, end-character: u32, severity: severity, message: string, code: option<string> }
  publish-diagnostics: func(path: string, list: list<diagnostic>) -> result<_, error>; // diagnostics ; remplace ce fichier, [] l'efface
  clear-diagnostics: func() -> result<_, error>;                                    // diagnostics
  set-status: func(id: string, text: string, tooltip: option<string>, command: option<string>) -> result<_, error>; // status-bar ; le même id remplace
  clear-status: func(id: string) -> result<_, error>;                               // status-bar
  ```
- Produces (`Host`) :
  - `fn publish_diagnostics(&self, plugin: &str, path: &Path, list: Vec<Diagnostic>)` ;
  - `fn clear_diagnostics(&self, plugin: &str)` ;
  - `fn set_status(&self, plugin: &str, item: StatusItem) -> Result<(), String>` ;
  - `fn clear_status(&self, plugin: &str, id: &str)` ;
  - `pub struct StatusItem { pub id: String, pub text: String, pub tooltip: Option<String>, pub command: Option<String> }`, exporté par la crate.
- Règles côté hôte :
  - **Diagnostics** : le chemin passe la même règle que `open-file` ; plus de 1000 éléments donnent `failed(rs.plugins.host.too_many_diagnostics)`.
  - **Barre d'état** : `command` doit commencer par `"{plugin}."`, sinon `deny(rs.plugins.host.not_its_command)`. Le texte est coupé à 64 caractères avec `…`.
- Côté app :
  - `Plugins.status: Mutex<BTreeMap<PathBuf, BTreeMap<(String, String), StatusItem>>>`, indexé par la racine du projet puis par `(plugin, id)`. Un 9ᵉ id d'une même extension donne `Err(tr!("rs.app.plugins.too_many_status_items"))`.
  - Après chaque changement, `AppHost::emit_all(Action::Status)` envoie l'action à **toutes** les fenêtres du projet, qui appellent `cx.notify()`. `pub fn plugin_status(&self, root: &Path) -> Vec<(String, StatusItem)>`.
  - **Diagnostics** : `shell.lsp.publish_diagnostics(&format!("{plugin}@{}", root.display()), &path_to_uri(path), json)`, au format LSP : `range`, `severity` 1–4, `message`, `code` et `source` = nom de l'extension. `clear_diagnostics` appelle `lsp.clear_diagnostics(source)`.
  - **Effacement à l'arrêt de l'instance** : chaque `loaded.retain` ou `remove` de `shell/plugins.rs` passe par `fn plugins_retain(&self, keep: impl FnMut(&(String, PathBuf), &Instance) -> bool)`. Elle efface les éléments et les diagnostics de chaque instance retirée, **avant** qu'une nouvelle puisse se charger. Une instance retirée qui appelle encore `set_status` ou `publish_diagnostics` est ignorée : `plugin_current(key, instance)` est faux.
  - **Rendu** : dans `status_bar`, après `task_items`, un `button` par élément avec le texte, l'infobulle (`tip`) si elle existe et, si `command` existe, `on_click` qui lance la commande par le chemin de `run_plugin_command`. Si la commande n'est plus dans `merged`, rien ne se passe.
- La fixture gagne `status <id> <text> [command]`, `unstatus <id>`, `diag <path> <n>` (n diagnostics d'erreur) et `undiag`.

- [ ] **Step 1: Tests**
  - `host.rs` :
    - `status_needs_its_permission_and_its_own_command` : sans `status-bar`, la réponse est `Denied` ; avec, `set-status a hi seoloon.other.cmd` est `Denied` et `set-status a hi <fixture>.cmd` arrive au `Fake` ; un texte de 100 caractères arrive coupé à 64 avec `…`.
    - `diagnostics_need_their_permission_and_stay_in_the_project` : sans `diagnostics`, la réponse est `Denied` ; `diag ../x 1` est `Denied` ; `diag src/a.rs 1001` est `Failed` ; `diag src/a.rs 2` arrive au `Fake` avec 2 éléments `Error`.
  - `shell/plugins.rs` : `a_removed_instance_leaves_no_status_item`. Avec deux instances simulées, `plugins_retain` en retire une : ses éléments partent et ceux de l'autre restent. Un `set_status` venu ensuite de l'instance retirée n'ajoute rien. Ce test se fait sur la structure d'état extraite (`StatusBoard`) si la `Shell` entière ne se construit pas en test : extraire alors `struct StatusBoard` avec `set`, `clear`, `drop_plugin` et `items(root)`.
- [ ] **Step 2: Lancer** `cargo test -p absinthe-plugins --test host -- status diagnostics` et `cargo test -p absinthe-app -- status`.
  - Expected : FAIL.
- [ ] **Step 3: Implémenter** selon les Interfaces.
- [ ] **Step 4: Lancer** `cargo test -p absinthe-plugins`, `cargo test -p absinthe-app` et `cargo test -p absinthe-i18n`.
  - Expected : PASS.
- [ ] **Step 5: Commit** `feat(plugins): barre d'etat et diagnostics`

### Task 4: Git et terminaux

**Files:**
- Modify: le WIT, `host.rs`, la fixture, `crates/app/src/shell/plugins.rs`, `crates/app/src/workbench/plugins.rs`, `crates/app/src/workbench.rs` (`typed_terminal` rend le `TermId`), `locales/*.json`
- Test: `crates/plugins/tests/host.rs`

**Interfaces:**
- Produces (WIT) :
  ```wit
  git: func(args: list<string>, timeout-ms: u32) -> result<output, error>;      // git, projet approuvé
  terminal-open: func(program: string, args: list<string>) -> result<u32, error>; // comme open-terminal ; son id
  terminal-send: func(id: u32, text: string) -> result<_, error>;                 // terminal ; aucun retour à la ligne ajouté
  ```
- Produces (`Host`) :
  - `fn git_program(&self) -> Option<PathBuf>` (le défaut cherche `git` sur le `PATH`) ;
  - `fn terminal_open(&self, plugin: &str, program: &str, args: &[String]) -> Result<u32, String>`, qui rend l'id du terminal d'Absinthe ;
  - `fn terminal_send(&self, terminal: u32, text: &str) -> Result<(), String>`.
- Hôte :
  - Le corps de `run`, du lancement jusqu'à `Output`, devient `fn execute(&mut self, exe: PathBuf, args: Vec<String>, timeout_ms: u32) -> Result<Output, Error>`, que `run` et `git` appellent.
  - **`git`** : `need(allows_git, "git")`, puis `need(trusted, untrusted_project)`, puis `git_program()` ou `failed(rs.plugins.host.git_not_found)`. Il s'exécute dans la racine du projet.
  - **`terminal-open`** : mêmes vérifications que `open-terminal`. L'instance garde `terminals: Vec<u32>` (16 au plus, sinon `failed(too_many_terminals)`), et l'id rendu à l'extension est l'index.
  - **`terminal-send`** : `need(allows_terminal, "terminal")`. Un id inconnu donne `failed(rs.plugins.host.no_such_terminal)`. La réussite de `terminal_send` ne vise que les terminaux de **cette** instance.
- App :
  - **`git_program`** : `futures::executor::block_on(shell.locate_git())`, puis `Located.program`.
  - **`terminal_open`** : `Action::Terminal { line, opened: Option<SyncSender<Result<u32, String>>> }`. La fenêtre appelle `typed_terminal`, qui rend désormais `Result<TermId, String>`, et renvoie l'id ; l'attente dure 10 s au plus. `open_terminal` (1.0) passe `opened: None`.
  - **`terminal_send`** : `shell.terminals.write(TermId(id), text.as_bytes())`. Un terminal fermé donne une erreur.
- La fixture gagne `git <args…>`, `term <program>` (id dans la clé `term`) et `type <text>`.

- [ ] **Step 1: Tests** (`host.rs`)
  - `git_needs_its_permission_and_a_trusted_project` : sans `git`, la réponse est `Denied("git")` ; avec `git` dans un projet non approuvé, elle est `Denied` ; avec `git` dans un projet approuvé, `git --version` a un stdout qui commence par `git version`. Le test est sauté, avec un message, si `git` n'est pas sur le `PATH`.
  - `a_plugin_types_only_in_its_own_terminals` : le `Fake` rend 41 à `terminal_open` et enregistre `sent`. Sans `terminal`, `type` est `Denied`. Avec, `term echo` puis `type hi` donne `sent == [(41, "hi")]`. `type` avant tout `term` donne `Failed(no_such_terminal)`.
- [ ] **Step 2: Lancer** `cargo test -p absinthe-plugins --test host -- git terminals`.
  - Expected : FAIL.
- [ ] **Step 3: Implémenter**. `run` doit garder ses tests verts après l'extraction de `execute`.
- [ ] **Step 4: Lancer** `cargo test -p absinthe-plugins` et `cargo test -p absinthe-app`.
  - Expected : PASS.
- [ ] **Step 5: Commit** `feat(plugins): git et terminaux d'une extension`

### Task 5: Réglages sur la page de l'extension

**Files:**
- Modify: `crates/app/src/settings/plugins.rs` (`installed_page`), `crates/app/src/shell/plugins.rs` (`Change::Setting`, `plugin_change`, `PluginInfo`, `plugins_list`), `locales/*.json`
- Test: `crates/app/src/shell/plugins.rs` (tests)

**Interfaces:**
- Consumes : `SettingDecl`, `setting_value`, `Store::set_setting` (tâche 1).
- Produces :
  - `Change::Setting { id: String, key: String, value: Option<String> }`. `plugin_change` l'écrit avec `set_setting` **sans recharger** l'extension, puis envoie `on-event("settings-changed", "")` à ses instances. C'est le même chemin que `plugins_settings_changed`, filtré sur ce plugin.
  - `PluginInfo` (`shell/plugins.rs`) gagne `settings: Vec<(SettingDecl, String)>`, rempli par `plugins_list` : la déclaration et la valeur actuelle par `setting_value`.
- Rendu : une section `title(tr!("rs.app.plugins.settings"))` sous les autorisations, une ligne par réglage. Le libellé est `title_fr` quand la langue est `fr`, sinon `title`, et la description (de la même langue) est en note.
  - `bool` : `switch`.
  - `choice` : `menu::dropdown`, comme le choix du thème plus bas dans ce fichier.
  - `string` et `number` : `input(...)`, enregistré à la validation (Entrée ou perte du focus).
  - Un `number` qui ne se lit pas comme un nombre affiche `danger(tr!("rs.app.plugins.not_a_number"))` et n'est pas enregistré.

- [ ] **Step 1: Test** `a_setting_change_keeps_the_plugin_running`. Après `Change::Setting`, l'instance chargée est la même (`Arc::ptr_eq`), et elle a reçu `settings-changed`. Écrire ce test sur la fonction qui choisit les instances à prévenir, si `plugin_change` n'est pas testable en entier.
- [ ] **Step 2: Lancer** `cargo test -p absinthe-app -- setting`.
  - Expected : FAIL.
- [ ] **Step 3: Implémenter** le changement, puis la section de la page.
- [ ] **Step 4: Lancer** `cargo test -p absinthe-app` et `cargo test -p absinthe-i18n`.
  - Expected : PASS.
- [ ] **Step 5: Commit** `feat(plugins): reglages d'une extension sur sa page`

### Task 6: Exemple, guide, essai dans l'app

**Files:**
- Modify: `examples/plugins/runner/` (manifeste, `src/lib.rs`, README), `crates/plugins/tests/examples.rs`, `docs/book/src/plugins-write.md`, `docs/book/src/plugins-use.md`

**Interfaces:**
- Consumes : toutes les fonctions des tâches 2 à 4.
- Runner :
  - Le manifeste gagne `status-bar = true` et `editor = true`, ainsi que `[[setting]] id = "port"`, `type = "number"`, `default = 30120`, avec les titres en/fr.
  - `connect` lit `setting-get("port")` au lieu de demander parmi 30120, 8080 et 3000.
  - `set-status("conn", "Runner: <port>", …, Some("seoloon.runner.connect"))` pendant la connexion, puis `clear-status` à la fermeture.
  - Une ligne reçue de la forme `ERROR <path>:<line> <message>` devient un diagnostic, et un `ask` propose de l'ouvrir (`open-file`).
- Guide :
  - `plugins-write.md` : une section « Editor and IDE (1.2) » avec un exemple court par fonction, les limites et la règle des commandes de barre d'état. Le format `[[setting]]` vient avec un exemple de manifeste.
  - `plugins-use.md` : ce que veulent dire `editor`, `diagnostics`, `status-bar`, `git` et `terminal`, et où changer les réglages d'une extension.

- [ ] **Step 1: Test** dans `examples.rs` : Runner se charge avec ses nouvelles autorisations, et `setting-get("port")` sans valeur gardée rend `"30120"`.
- [ ] **Step 2: Lancer** `cargo test -p absinthe-plugins --test examples`.
  - Expected : FAIL, puis PASS après l'exemple.
- [ ] **Step 3: Essai dans l'app**, avec la build debug et un dossier de données à part.
  - Installer Runner : les nouvelles autorisations apparaissent avec leurs textes.
  - Mettre le port à 30121 sur la page de l'extension, puis lancer un serveur local qui envoie `ERROR src/main.rs:3 boom`.
  - Lancer « Runner: connect » : l'élément « Runner: 30121 » apparaît dans la barre d'état. Le problème apparaît dans Problèmes, et la question ouvre `src/main.rs` à la ligne 3.
  - Désactiver Runner : l'élément et le problème disparaissent.
- [ ] **Step 4: Lancer** toutes les suites : `absinthe-plugins`, `absinthe-app` et `absinthe-i18n`. Lancer aussi `cargo clippy -p absinthe-plugins --tests`.
  - Expected : PASS, sans avertissement.
- [ ] **Step 5: Commit** `feat(exemples): Runner montre son etat, ses erreurs et son port` et `docs(plugins): editeur et IDE`
