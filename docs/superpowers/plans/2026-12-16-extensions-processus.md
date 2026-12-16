# Extensions, étape 2 : vie par projet, processus, minuteries, événements — plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Une extension vit avec son projet, lance des programmes en arrière-plan dont elle reçoit la sortie au fil de l'eau, pose des minuteries et reçoit les nouveaux événements de l'éditeur.

**Architecture:** Le WIT passe en `1.2.0` avec un monde `plugin-v2` qui ajoute trois exports optionnels ; l'hôte les cherche par nom, donc un composant 1.0 se charge comme avant. Processus, minuteries et événements déposent dans une **boîte** (`Inbox`) propre à l'instance ; l'app vide la boîte sur un fil bloquant quand l'hôte la réveille, ce qui fusionne ce qui arrive pendant que l'extension travaille. L'app garde une instance par extension et par projet, arrêtée avec la dernière fenêtre du projet.

**Tech Stack:** Rust, wasmtime (component model, `wit-bindgen` 0.57 côté extension), GPUI.

**Spec:** `docs/superpowers/specs/2026-12-16-extensions-acces-design.md` — § 3, § 4, § 7 (événements et minuteries seulement), § 9. Les outils (§ 8, « identifiant d'un outil » du § 4) sont l'étape 5.

## Global Constraints

- Textes en anglais et français (`locales/*.json`, `tr!`) ; nouvelles clés `rs.app.plugins.<clé>` / `rs.plugins.host.<clé>`. Le guide `docs/book` est en anglais.
- Ce que `spawn` peut lancer : un nom du `PATH` couvert par `process:<nom>`, un programme que l'utilisateur a choisi par `pick-program` pour cette extension, ou n'importe quoi avec `full`. Jamais dans un projet non approuvé.
- Sortie « au fil de l'eau, morceaux fusionnés tant que l'extension n'a pas fini le précédent (pas de délai fixe) ».
- Les processus d'une extension s'arrêtent avec elle (`absinthe_core::process::KillOnClose` sous Windows, comme `run`).
- Un composant compilé pour l'API 1.0 se charge et marche comme avant.
- Limites : 16 processus vivants par instance, 64 minuteries, minuterie d'au moins 10 ms, 1 Mio de sortie en attente par processus (au-delà, la lecture du tuyau attend : le programme ralentit, rien n'est perdu).
- Builds : `CARGO_TARGET_DIR=D:/DEV/_build/absinthe CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0`.

## Review Focus

- Programme très bavard et extension lente → la sortie se fusionne, la mémoire reste bornée (1 Mio par processus), l'IDE reste fluide (test tâche 2).
- Dernière fenêtre d'un projet fermée pendant qu'un programme d'extension tourne → le programme et ses enfants s'arrêtent (vérification dans l'app, tâche 4).
- Deux fenêtres sur le même projet → une seule instance ; un avis va à la fenêtre de l'appel, sinon à une autre du projet (tâche 4).
- Une extension plante dans `on-process-output` → ses processus et minuteries s'arrêtent, un message la nomme, les autres extensions continuent (test tâche 2).
- Retrait d'une autorisation de l'extension A → B garde ses processus (tâche 4).

---

### Task 1: WIT 1.2, boîte de livraison et minuteries

**Files:**
- Create: `crates/plugins/tests/fixture/plugin-1.0.wasm` (le fixture actuel compilé, **avant** toute modification du WIT)
- Create: `crates/plugins/src/inbox.rs`
- Modify: `crates/plugins/wit/absinthe-plugin.wit`, `crates/plugins/src/host.rs`, `crates/plugins/src/lib.rs`, `crates/plugins/src/manifest.rs` (`API_VERSION` → `1.2.0`)
- Modify: `crates/plugins/tests/fixture/src/lib.rs` (monde `plugin-v2`)
- Test: `crates/plugins/tests/host.rs`

**Interfaces:**
- WIT, interface `host` (paquet `absinthe:plugin@1.2.0`) :
  `spawn: func(program: string, args: list<string>, cwd: option<string>, env: list<tuple<string, string>>) -> result<u32, error>;`
  `write-stdin: func(id: u32, data: list<u8>) -> result<_, error>;` (vide : ferme l'entrée)
  `kill: func(id: u32) -> result<_, error>;`
  `pick-program: func(title: string) -> option<string>;`
  `set-timer: func(id: u32, ms: u32, repeat: bool);` `clear-timer: func(id: u32);`
- WIT : `world plugin-v2 { include plugin; export on-process-output: func(id: u32, stderr: bool, data: list<u8>); export on-process-exit: func(id: u32, code: option<s32>); export on-timer: func(id: u32); }` ; `world plugin` inchangé.
- Produces (`crate::inbox`) : `#[derive(Clone)] pub struct Inbox` avec `pub fn event(&self, kind: &str, path: &str)` (un même `kind`+`path` en attente n'est gardé qu'une fois) ; `pub(crate)` : `output(id, stderr, data)`, `exit(id, code)`, `timer(id)`.
- Produces (`host`) : `Host::wake(&self, plugin: &str) {}` (appelé quand la boîte reçoit quelque chose) ; `Plugin::inbox(&self) -> Inbox` ; `Plugin::deliver(&mut self) -> Result<(), PluginError>` (vide la boîte : sorties consécutives d'un même processus et flux fusionnées, minuteries en double fusionnées, ordre gardé ; chaque appel a le budget `ACTIVATE` ; un export absent est sauté).
- `spawn`, `write-stdin`, `kill` rendent `failed` dans cette tâche ; `pick-program` rend `none` (tâche 2).

- [ ] **Step 1: Garder l'ancien composant** — compiler le fixture actuel (`cargo build --release --target wasm32-wasip2` dans `crates/plugins/tests/fixture`, avec `CARGO_TARGET_DIR` ci-dessus + `/wasm-fixture`) et copier `fixture.wasm` en `crates/plugins/tests/fixture/plugin-1.0.wasm`.
- [ ] **Step 2: Tests** (`tests/host.rs` ; le fixture passe à `plugin-v2` avec les commandes `get <clé>` → `storage-get`, `timer <ms> <repeat>` → `set-timer(1, …)`, `clear` → `clear-timer(1)`, et `on-timer` qui ajoute 1 à la clé `ticks`) :
  - `a_plugin_built_for_api_1_0_still_loads`: charger `plugin-1.0.wasm` ; `run_command("echo", "x") == Ok("x")` ; `deliver()` est `Ok`.
  - `a_repeating_timer_ticks_until_cleared`: `timer 20 true` ; boucle (≤ 5 s) `deliver` + `get ticks` jusqu'à ≥ 2 ; `clear` ; après 200 ms et `deliver`, `ticks` ne bouge plus.
  - `ticks_that_wait_are_delivered_once`: `timer 10 true`, attendre 300 ms sans `deliver`, un `deliver` → `ticks == 1`.
  - `the_same_event_waiting_twice_is_delivered_once`: `inbox().event("document-changed", "a.rs")` deux fois, `deliver` → le panneau `events` reçoit une seule fois `document-changed a.rs` (le `Fake` garde ses `post_to_panel`).
  - `wake_is_called_when_something_arrives`: le `Fake` compte ses `wake` ; `timer 10 false` → ≥ 1 réveil en 1 s.
- [ ] **Step 3: Lancer** `cargo test -p absinthe-plugins --test host` → échecs de compilation (fonctions et monde absents).
- [ ] **Step 4: Écrire** WIT, `inbox.rs`, `deliver`, minuteries (un fil par minuterie, annulé par un drapeau ; même id = remplacée ; `ms.max(10)` ; 64 au plus, au-delà `set-timer` est ignoré et journalisé). Instancier par `linker.instantiate` puis `Bindings::new`, et chercher les trois exports avec `instance.get_typed_func` (optionnels). Quand le `State` est détruit, ses minuteries s'arrêtent.
- [ ] **Step 5: Relancer** `cargo test -p absinthe-plugins` → tout passe (les exemples compilent toujours contre le monde `plugin`).
- [ ] **Step 6: Commit** — `feat(plugins): API 1.2, boite de livraison et minuteries`.

### Task 2: Processus en arrière-plan

**Files:**
- Create: `crates/plugins/src/process.rs`
- Modify: `crates/plugins/src/host.rs`, `crates/plugins/tests/fixture/src/lib.rs`
- Test: `crates/plugins/tests/host.rs`

**Interfaces:**
- Consumes : `Inbox` (`output`, `exit`), `Host::wake` (tâche 1).
- Produces : `Inbox::wait_room(&self, id: u32)` (`pub(crate)`, attend que moins de 1 Mio de ce processus attende) ;
  `Host::pick_program(&self, plugin: &str, title: &str) -> Option<PathBuf> { None }` (l'app retient le choix) ; `Host::picked_programs(&self, plugin: &str) -> Vec<PathBuf> { Vec::new() }`.
- Règle de `spawn` : `need(allows_process(program) || program est un chemin absolu présent dans picked_programs || full)`, puis `need(trusted)`. Un nom passe par `find_program` ; un chemin absolu doit exister. `cwd` relatif au projet et dedans (`is_inside`), sauf `full` qui accepte un chemin absolu ; `None` : racine du projet. `env` s'ajoute à l'environnement de l'IDE. Pas de fenêtre console (`CREATE_NO_WINDOW`), `KillOnClose` sous Windows.
- Ids : compteur par instance, jamais réutilisé. `kill` et `write-stdin` d'un id inconnu → `failed`. `kill` attend la fin et livre `on-process-exit`.

- [ ] **Step 1: Tests** (fixture : `spawn <prog> <args…>` → id dans la clé `proc` ; `stdin <texte>` / `eof` ; `kill` ; `pick` → `pick-program` ; `on-process-output` ajoute à la clé `out`, `on-process-exit` écrit `exit`. `Fake` : `pick_program` rend `env!("CARGO")`, `picked_programs` aussi ; un drapeau `trusted`.)
  - `a_background_program_streams_its_output_and_exit`: `process = ["cargo"]` ; `spawn cargo --version` ; boucle `deliver` → `out` contient `cargo`, `exit` vaut `Some(0)`.
  - `stdin_reaches_the_program`: `process = ["sort"]` ; `spawn sort`, `stdin "b\na\n"`, `eof` → `out` contient `a` avant `b`.
  - `kill_ends_the_program`: `spawn sort`, `kill` → `exit` est écrit.
  - `a_picked_program_runs_without_process_permission`: aucune autorisation ; `pick`, puis `spawn <chemin de cargo> --version` réussit ; `spawn git` → `Denied`.
  - `no_background_program_in_restricted_mode`: `full`, projet non approuvé → `spawn cargo` refusé sans `process:` dans le message.
  - `a_crash_while_receiving_output_stops_the_plugin`: le fixture panique si la sortie reçue contient `panic` ; `spawn cargo panic` (cargo répond « no such command: `panic` » sur stderr) → `deliver` rend `Err(PluginError::Trap(_))` ; l'appel suivant rend `Stopped`.
  - `at_most_16_programs_at_once`: 16 `spawn sort` réussissent, le 17ᵉ rend `failed`.
  - `a_noisy_program_waits_for_a_slow_plugin` (test unitaire de `inbox.rs`) : `output(1, false, 1 Mio)` puis, dans un fil, `wait_room(1)` ne rend pas la main en 100 ms ; après un vidage de la boîte il la rend.
- [ ] **Step 2: Lancer** `cargo test -p absinthe-plugins --test host` → échecs.
- [ ] **Step 3: Écrire** `process.rs` : un fil de lecture par flux (morceaux de 64 Kio), qui dépose dans la boîte et attend (condvar de la boîte) tant que 1 Mio de ce processus attend ; un fil d'attente qui dépose `exit`. Les processus vivent dans le `State` ; leur `Drop` les tue.
- [ ] **Step 4: Relancer** `cargo test -p absinthe-plugins` → tout passe.
- [ ] **Step 5: Commit** — `feat(plugins): programmes en arriere-plan`.

### Task 3: Exemple « Runner »

**Files:**
- Create: `examples/plugins/runner/{absinthe-plugin.toml,Cargo.toml,src/lib.rs,README.md,icon.svg}`
- Modify: `crates/plugins/tests/examples.rs`

**Interfaces:**
- Consumes : monde `plugin-v2`, `pick-program`, `spawn`, `kill`, `set-timer` (tâches 1, 2).
- Manifeste : `id = "seoloon.runner"`, `api = "^1.2"`, `activation = ["project-opened"]`, aucune autorisation ; commandes `seoloon.runner.run` (« Runner: run a program… ») et `seoloon.runner.stop` (« Runner: stop »), `wasm = true`.
- Comportement : `run` → `pick-program("Program to run")`, `spawn` à la racine, minuterie répétée de 5 s qui journalise « running for Ns » ; sortie → `log` ; fin → `notify` avec le code, minuterie arrêtée ; `stop` → `kill`.

- [ ] **Step 1: Test** — `every_example_packs_installs_and_works` construit aussi `runner` ; compte attendu `commands.len()` 2 → 4 ; et `runner` chargé répond `Ok` à `run_command("seoloon.runner.stop", "{}")` sans processus (message « nothing is running »).
- [ ] **Step 2: Lancer** `cargo test -p absinthe-plugins --test examples` → échec (exemple absent).
- [ ] **Step 3: Écrire** l'exemple.
- [ ] **Step 4: Relancer** → passe.
- [ ] **Step 5: Commit** — `feat(exemples): extension Runner`.

### Task 4: Une instance par projet

**Files:**
- Modify: `crates/app/src/shell/plugins.rs` (`Plugins`, `AppHost`, `with_plugin`, `plugin_window`, `plugin_change`, `plugins_changed`, `plugin_event`)
- Modify: `crates/app/src/shell/watch.rs:55-70` (dernière fenêtre du projet fermée)

**Interfaces:**
- Consumes : `Plugin::inbox`, `Plugin::deliver`, `Host::wake` (tâche 1).
- `loaded` clé `(plugin, racine du projet)` ; valeur `Arc<Loaded>` avec `instance: Mutex<(Plugin, Arc<AppHost>)>`, `inbox: Inbox`, `scheduled: AtomicBool`.
- `AppHost.window: Mutex<u64>` mis à jour à chaque appel ; `emit` vise cette fenêtre, sinon une autre fenêtre du même projet (`windows: HashMap<u64, (PathBuf, UnboundedSender<Action>)>`).
- `AppHost::wake` : si `scheduled` passe de faux à vrai, `spawn_blocking` → `scheduled = false` puis `deliver` sous le verrou ; un échec passe par le même chemin qu'un échec de `with_plugin` (avis, `failed`, instance retirée).
- `fn plugins_changed(&self, only: Option<&str>)` : ne retire que l'instance de `only` (toutes si `None`). Appelé avec l'id par `plugin_change` et la révocation par l'index.
- `pub fn plugins_project_closed(self: &Arc<Self>, root: &Path)` : livre `project-closed` aux instances du projet puis les retire (leurs processus et minuteries s'arrêtent). Appelé par `watch.rs` quand la dernière fenêtre se ferme.
- À la première fenêtre d'un projet (`plugin_window`) : chaque extension active dont `activation` contient `project-opened` ou `*` est chargée et reçoit `project-opened`.

- [ ] **Step 1: Test** (`shell/plugins.rs`, module `tests`) — `only_the_changed_plugin_is_reloaded`: une `HashMap` de clés `(plugin, racine)` passée à la fonction pure `fn kept(key: &(String, String), only: Option<&str>) -> bool` ; et `a_window_falls_back_to_another_of_its_project`: fonction pure `fn route(windows: &HashMap<u64, PathBuf>, last: u64, root: &Path) -> Option<u64>` (fenêtre fermée → une autre du même projet, jamais d'un autre projet).
- [ ] **Step 2: Lancer** `cargo test -p absinthe-app -- kept route` → échec de compilation.
- [ ] **Step 3: Écrire** ce qui est décrit ci-dessus ; `manifest.wants_event` accepte aussi `*`.
- [ ] **Step 4: Relancer** `cargo test -p absinthe-app` → passe.
- [ ] **Step 5: Voir dans l'app** (dossier de données à part) avec Runner installé depuis son dossier : deux fenêtres sur le même projet → `Runner: run a program…` dans l'une, `stop` dans l'autre arrête le programme ; un programme lancé puis la dernière fenêtre du projet fermée → le processus disparaît (`tasklist`).
- [ ] **Step 6: Commit** — `feat(plugins): une instance d'extension par projet`.

### Task 5: Choisir un programme

**Files:**
- Modify: `crates/plugins/src/store.rs` (`State.programs`, `Installed.programs`, `add_program`, `remove_program`)
- Modify: `crates/app/src/shell/plugins.rs` (`Action::PickProgram`, `AppHost::pick_program`, `AppHost::picked_programs`, `PluginInfo.programs`, `Change::ForgetProgram`)
- Modify: la fenêtre qui reçoit les `Action` (là où `Action::Pick` est traité), `crates/app/src/settings/plugins.rs` (section des autorisations)
- Test: `crates/plugins/tests/store.rs`

**Interfaces:**
- Produces : `Store::add_program(&self, id: &str, path: &str) -> Result<(), String>`, `Store::remove_program(&self, id: &str, path: &str) -> Result<(), String>`, `pub programs: BTreeSet<String>` sur `Installed` ; `Action::PickProgram { plugin: String, title: String, answer: SyncSender<Option<PathBuf>> }` ; `Change::ForgetProgram { id: String, path: String }`.
- Le sélecteur est celui d'Absinthe pour un fichier (comme « Installer un fichier… ») ; son titre : `rs.app.plugins.pick_program_title` = « {plugin} : {title} ». La page de l'extension liste chaque programme choisi (`rs.app.plugins.chosen_program` = « Lancer {path} (choisi par vous) ») avec « Retirer ».

- [ ] **Step 1: Test** `a_picked_program_is_remembered_until_forgotten`: `add_program` → `list()[0].programs` le contient ; une mise à jour le garde ; `remove_program` → vide.
- [ ] **Step 2: Lancer** → échec. **Step 3: Écrire.** **Step 4: Relancer** `cargo test -p absinthe-plugins` et `cargo test -p absinthe-i18n` → passe.
- [ ] **Step 5: Voir dans l'app** : `Runner: run a program…` ouvre le sélecteur, le programme tourne, sa sortie est dans le journal de l'extension ; la page de Runner montre le programme avec « Retirer » ; après « Retirer », un nouveau `spawn` de ce chemin est refusé.
- [ ] **Step 6: Commit** — `feat(plugins): un programme choisi par l'utilisateur`.

### Task 6: Nouveaux événements

**Files:**
- Modify: `crates/app/src/shell.rs` (`followed` → `document-changed` ; `update_settings` → `settings-changed`)
- Modify: `crates/app/src/workbench.rs` (`close_panel` / `close_guarded` d'un éditeur → `document-closed` ; changement de l'éditeur actif et de la sélection, comparés là où la barre d'état lit déjà l'éditeur focalisé, `editor_status` de `workbench/chrome.rs`)
- Modify: `crates/app/src/shell/plugins.rs` (`plugin_event` passe par la boîte : `inbox().event(..)` + réveil, plus d'appel direct)

**Interfaces:**
- Consumes : `Inbox::event`, livraison de la tâche 4.
- Événements : `document-changed`, `document-closed`, `active-editor-changed`, `selection-changed` (chemin relatif au projet ; reçus par les extensions dont `activation` vise le fichier) ; `settings-changed` (chemin vide ; instances déjà chargées, tous projets) ; `project-opened` / `project-closed` (tâche 4). `selection-changed` donne la sélection à `selection()` pendant l'appel.
- Le `Workbench` garde `plugin_seen: (Option<PathBuf>, Option<(usize, usize, usize, usize)>)` (fichier actif, sélection) et n'émet que ce qui a changé.

- [ ] **Step 1: Test** — la fusion est couverte par `the_same_event_waiting_twice_is_delivered_once` (tâche 1). Ajouter dans `shell/plugins.rs` la fonction pure `fn wanted(activation: &[String], event: &str, language: Option<&str>, file: &str) -> bool` et `a_document_event_follows_activation`: `file:*.lua` reçoit `document-changed` pour `a.lua`, pas pour `a.rs` ; `*` reçoit tout ; `project-opened` seul ne reçoit que `project-opened`/`project-closed`.
- [ ] **Step 2: Lancer** → échec. **Step 3: Écrire.** **Step 4: Relancer** `cargo test -p absinthe-app` → passe.
- [ ] **Step 5: Voir dans l'app** avec une version locale de Runner qui journalise chaque événement : taper (un seul `document-changed` par rafale quand l'extension est lente), changer d'onglet, sélectionner, fermer un onglet, changer un réglage.
- [ ] **Step 6: Commit** — `feat(plugins): nouveaux evenements de l'editeur`.

### Task 7: Guide

**Files:**
- Modify: `docs/book/src/plugins-write.md` (API 1.2 : `plugin-v2`, processus, `pick-program`, minuteries, événements, `activation = ["project-opened"]`, vie par projet), `docs/book/src/plugins-use.md` (programmes choisis, « Retirer »).

- [ ] **Step 1: Écrire** ; **Step 2:** `cargo test -p absinthe-i18n` ; **Step 3: Commit** — `docs(plugins): API 1.2`.
