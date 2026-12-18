# Extensions, étape 3 : connexions, réseau et disque par WASI — plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Une extension parle à un serveur local ou nommé par une connexion TCP/UDP qui dure (données reçues au fil de l'eau), utilise la bibliothèque standard de son langage pour lire le disque et ouvrir de courtes connexions (WASI), et `fetch` atteint `localhost` en HTTP — chaque porte derrière une autorisation que l'utilisateur a cochée.

**Architecture:** Les connexions suivent exactement la mécanique des processus de l'étape 2 : l'hôte lit chaque socket sur son fil, dépose dans la boîte (`Inbox`) de l'instance, l'app livre quand l'extension est libre ; l'écriture passe par un fil borné. Le contexte WASI, vide aujourd'hui, est construit à partir des autorisations accordées : dossiers préouverts (le projet toujours en lecture seule) et sockets WASI filtrées par adresse. Le WIT reste `absinthe:plugin@1.2.0` (pas encore publié : vérifié, aucune étiquette `v*` ne contient `a002f69`) ; `plugin-v2` gagne deux exports optionnels.

**Tech Stack:** Rust, wasmtime / wasmtime-wasi 51 (`WasiCtxBuilder::preopened_dir`, `FsPerms`, `socket_addr_check`, `allow_tcp`, `allow_udp`, `allow_ip_name_lookup`), `wit-bindgen` 0.57 côté extension.

**Spec:** `docs/superpowers/specs/2026-12-16-extensions-acces-design.md` — § 5 et § 6, avec les autorisations du § 2 qui les ouvrent (`network:localhost`, `fs:home:*`, `fs:any:*`).

## Global Constraints

- Textes en anglais et français (`locales/*.json`, `tr!`) ; nouvelles clés `rs.plugins.host.<clé>` et `permissionText.<clé>`. Le guide `docs/book` est en anglais.
- `network:localhost` : « HTTP (pas seulement HTTPS) et sockets vers `localhost`/`127.0.0.1`/`::1` ». `network:<hôte>` : connexions vers cet hôte. `full` : partout.
- « Le projet est préouvert **en lecture seule** même avec `fs:project:write` ; l'écriture dans le projet reste sur `write-file` » (refus de `.git`, `.absinthe`, `.vscode`, `.husky` gardé). `fs:home:*` et `fs:any:*` préouvrent le dossier personnel ou tous les disques « dans le mode accordé ». `full` préouvre tout en écriture.
- Sockets WASI « filtrées par adresse (`localhost` seulement, ou tout pour `full`) ». Les connexions longues passent par `connect` (§ 5).
- Mode restreint : connexions, disque et réseau restent régis par les autorisations (rien de tout ça ne **lance** un programme).
- Un composant 1.0 et un composant `plugin-v2` de l'étape 2 se chargent et marchent comme avant.
- Limites : 16 connexions ouvertes par instance, 10 s pour se connecter (temps d'attente, pas celui de l'extension), 1 Mio en attente par connexion (au-delà, la lecture attend), 1 Mio par `send`, file d'envoi de 16.
- Builds : `CARGO_TARGET_DIR=D:/DEV/_build/absinthe CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0`.

## Review Focus

- Un hôte nommé (`network:exemple.com`) dont le DNS répond `127.0.0.1` → refusé sans `network:localhost` : on n'atteint pas cet ordinateur par un détour (test tâche 3).
- `fs:project:write` → WASI ne peut toujours pas écrire `.git/hooks` du projet (test tâche 2).
- Avec `network:localhost` seul, une résolution DNS par WASI est refusée (une requête DNS fait sortir des données) (test tâche 2).
- Un serveur qui envoie beaucoup à une extension lente → 1 Mio en attente au plus, puis la lecture attend ; une extension qui s'arrête ferme ses connexions et libère leurs fils (tests tâche 3).
- Des datagrammes UDP arrivés pendant que l'extension travaille ne sont pas collés (test tâche 3).

---

### Task 1: Autorisations réseau local et disque, `fetch` en HTTP local

**Files:**
- Modify: `crates/plugins/src/manifest.rs` (validation `fs`, `Permissions::allows_local`), `crates/plugins/src/host.rs` (`fetch`), `crates/app/src/plugins.rs` (`permission_text`), `locales/en.json`, `locales/fr.json`
- Test: `crates/plugins/tests/manifest.rs`, `crates/plugins/tests/host.rs`, `crates/app/src/plugins.rs` (module de tests existant ou nouveau)

**Interfaces:**
- Produces (`manifest`) : valeurs `fs` acceptées : `project:read`, `project:write`, `home:read`, `home:write`, `any:read`, `any:write` (affichées `fs:home:read`…). `pub fn allows_local(&self) -> bool` = `full` ou `network` contient `localhost` (sans casse).
- Produces (`host`) : `fn url_host(url: &str) -> Option<(bool, &str)>` remplace `https_host` : `(https, hôte)` pour `http://` et `https://`, sans identifiants (`@`, `\` refusés comme aujourd'hui), port numérique ôté, IPv6 entre crochets gardé tel quel (`[::1]`). `fn is_local(host: &str) -> bool` : `localhost`, `127.0.0.1`, `[::1]`, `::1` (sans casse).
- Règle de `fetch` : `https` → `allows_host(hôte)` ou `allows_local()` si `is_local` ; `http` → `is_local(hôte) && allows_local()`, ou `full`. Refus : `need` avec `network:<hôte>` (ou `network:localhost` quand l'hôte est local).
- Textes : `permissionText.contact_programs_on_this` (« Connect to programs on this computer (localhost) » / « Se connecter aux programmes de cet ordinateur (localhost) »), `permissionText.read_your_personal_folder` / `modify_your_personal_folder` (« … including the Git settings of projects there » / « … y compris les réglages Git des projets qui s'y trouvent »), `permissionText.read_all_your_disks` / `modify_all_your_disks` (même ajout). `network:localhost` prend son texte propre au lieu de « Contact localhost on the Internet ».

- [ ] **Step 1: Tests**
  - `manifest.rs` : `home_and_any_disk_access_are_accepted` — `fs = ["home:read", "any:write"]` se valide, `list()` contient `fs:home:read` et `fs:any:write` ; `fs = ["disk:read"]` est refusé.
  - `host.rs` : `http_reaches_this_computer_only_with_network_localhost` — sans autorisation, `fetch http://127.0.0.1:9/` est `Denied` et mentionne `network:localhost` ; avec `network = ["localhost"]`, `http://localhost:9/x`, `http://127.0.0.1:9/` et `http://[::1]:9/` ne sont **pas** `Denied` (le `Fake` n'a pas de réseau : `Failed` attendu), `http://example.com/` reste `Denied` ; avec `full`, `http://example.com/` n'est pas `Denied`.
  - `crates/app/src/plugins.rs` : `local_network_and_disks_have_their_own_words` — `permission_text("network:localhost")`, `("fs:home:write")`, `("fs:any:read")` ne contiennent pas le texte de `contact_on_the_internet` / `read_project_files`, et diffèrent deux à deux.
- [ ] **Step 2: Lancer** `cargo test -p absinthe-plugins` puis `cargo test -p absinthe-app -- plugins::` — Expected : les trois tests échouent (refus de `home:read`, `Denied` pour `http`, texte générique).
- [ ] **Step 3: Implémenter** selon les Interfaces ; clés triées dans les deux `locales/*.json`.
- [ ] **Step 4: Lancer** les mêmes commandes et `cargo test -p absinthe-i18n` — Expected : PASS.
- [ ] **Step 5: Commit** `feat(plugins): reseau local et disque au-dela du projet`

### Task 2: Disque et sockets par WASI

**Files:**
- Modify: `crates/plugins/src/host.rs` (construction du contexte WASI dans `Runtime::load`, `Host::home`)
- Modify: `crates/plugins/tests/fixture/src/lib.rs`, `crates/plugins/tests/host.rs`

**Interfaces:**
- Produces : `Host::home(&self) -> Option<PathBuf> { std::env::home_dir() }` (défaut ; le `Fake` des tests le pointe vers un dossier temporaire).
- Produces : `fn wasi(granted: &Permissions, root: Option<&Path>, home: Option<&Path>) -> WasiCtx` dans `host.rs`. Chemins vus par l'extension (noms qui ne se chevauchent jamais) :
  - `/project` → racine du projet, `FsPerms::ReadOnly`, si une autorisation `fs:project:*` ou `full` ;
  - `/home` → dossier personnel, `ReadWrite` avec `home:write`, `ReadOnly` avec `home:read`, `ReadWrite` avec `full` ;
  - `/disk/<lettre>` (Windows, chaque `X:\` qui existe, lettre en minuscule) ou `/disk` (`/` ailleurs) : `any:write` / `full` → `ReadWrite`, `any:read` → `ReadOnly`.
  - Sockets : `allow_tcp(true)` et `allow_udp(true)` si `allows_local()` ; `socket_addr_check` → `full` ou adresse de bouclage (`ip().is_loopback()`) ; `allow_ip_name_lookup(full)` seulement.
- Fixture, nouvelles commandes : `fs-read <chemin>` → `std::fs::read_to_string`, `fs-write <chemin>` → `std::fs::write(chemin, "x")`, `tcp <port>` → `std::net::TcpStream::connect(("127.0.0.1", port))` puis lit jusqu'à la fin, `lookup <nom>` → `(nom, 80).to_socket_addrs()`. Chacune rend `Ok(texte)` ou `Err(format!("{e}"))`.

- [ ] **Step 1: Tests** (`host.rs` ; le projet de test contient `a.txt` = `hello` et `.git/config`)
  - `the_project_is_read_only_through_wasi` — avec `fs:project:read` : `fs-read /project/a.txt == Ok("hello")` ; avec `fs:project:write` : `fs-write /project/b.txt` et `fs-write /project/.git/hooks/pre-commit` sont `Err`, et `write-file b.txt` (fonction de l'hôte) réussit toujours.
  - `no_disk_without_a_permission` — sans `fs` : `fs-read /project/a.txt` est `Err`.
  - `the_home_folder_follows_its_permission` — `Fake::home` = dossier temporaire avec `h.txt` : `home:read` lit `/home/h.txt`, refuse `fs-write /home/n.txt` ; `home:write` l'écrit (le fichier existe sur le disque).
  - `all_disks_with_any_read` — `any:read` lit le `a.txt` du projet par son chemin `/disk/…` (Windows : `/disk/<lettre>/…` avec `/`) ; `fs-write` au même endroit est `Err`.
  - `wasi_sockets_reach_this_computer_only` — un `TcpListener` du test sur `127.0.0.1:0` écrit `pong` puis ferme ; sans autorisation `tcp <port>` est `Err` ; avec `network = ["localhost"]` il rend `Ok("pong")` ; `lookup example.com` est `Err` avec `network:localhost` seul.
- [ ] **Step 2: Lancer** `cargo test -p absinthe-plugins --test host` — Expected : les cinq tests échouent (aucun dossier ni socket dans le contexte WASI vide), sauf `no_disk_without_a_permission` qui passe déjà : c'est le garde-fou.
- [ ] **Step 3: Implémenter** `wasi(...)` et l'appeler dans `Runtime::load` à la place de `WasiCtxBuilder::new().build()`. Un dossier préouvert qui échoue (disque absent) est sauté, pas une erreur de chargement.
- [ ] **Step 4: Lancer** `cargo test -p absinthe-plugins` — Expected : PASS, tests de l'étape 2 compris.
- [ ] **Step 5: Commit** `feat(plugins): disque et sockets locales par WASI`

### Task 3: Connexions

**Files:**
- Create: `crates/plugins/src/socket.rs` (`mod socket;` dans `lib.rs`)
- Modify: `crates/plugins/wit/absinthe-plugin.wit`, `crates/plugins/src/inbox.rs`, `crates/plugins/src/host.rs`, `crates/plugins/src/process.rs` (fil d'écriture partagé), `locales/*.json`
- Modify: `crates/plugins/tests/fixture/src/lib.rs`, `examples/plugins/runner/src/lib.rs` (deux exports vides pour compiler)
- Test: `crates/plugins/tests/host.rs`, tests unitaires de `inbox.rs` et `socket.rs`

**Interfaces:**
- WIT, interface `host` : `enum protocol { tcp, udp }` ; `connect: func(protocol: protocol, host: string, port: u16) -> result<u32, error>;` `send: func(id: u32, data: list<u8>) -> result<_, error>;` (TCP : un flux ; UDP : un datagramme) `close: func(id: u32) -> result<_, error>;`
- WIT : `world plugin-v2` ajoute `export on-socket-data: func(id: u32, data: list<u8>);` et `export on-socket-closed: func(id: u32);` (cherchés par nom comme ceux de l'étape 2 ; absents → sautés).
- Produces (`inbox`) : `pub(crate) enum Source { Program(u32), Socket(u32) }` ; `wait_room(source: Source)` (les octets en attente sont comptés par source, ids des processus et des connexions séparés) ; `socket_data(id: u32, data: Vec<u8>, join: bool)` (TCP `join = true` : collé au morceau précédent de la même connexion ; UDP `false`) ; `socket_closed(id: u32)`.
- Produces (`process`) : `pub(crate) fn writer(sink: impl Write + Send + 'static) -> SyncSender<Vec<u8>>` (le fil borné de `write-stdin`, réutilisé ; `write` et sa limite de 1 Mio passent par lui).
- Produces (`socket`) : `pub(crate) struct Sockets` (`Default`) avec `connect(&mut self, protocol, addrs: &[SocketAddr], inbox: &Inbox) -> Option<io::Result<u32>>` (`None` au-delà de 16), `send(&mut self, id, data) -> Option<io::Result<()>>`, `close(&mut self, id) -> bool` ; une connexion fermée ou perdue envoie `socket_closed` une fois. Le `Drop` d'une connexion fait `shutdown(Both)` (TCP) : le fil de lecture se termine.
- Produces (`host`) : `fn reachable(granted: &Permissions, host: &str, addr: &SocketAddr) -> bool` = `full`, sinon si l'adresse est de bouclage ou non spécifiée → `allows_local()`, sinon `!is_local(host) && allows_host(host)`. `connect` : `need` sur le nom (`network:localhost` si `is_local`, sinon `network:<hôte>`), résolution et connexion dans `waiting` (10 s), puis **chaque** adresse résolue passe `reachable` (sinon `Denied`). Erreurs : `rs.plugins.host.too_many_connections` (« {n} connections at most » / « {n} connexions au plus »), `no_such_connection` (« no connection {id} » / « aucune connexion {id} ») ; `send` réutilise `write_too_large` et `input_full`.
- Fixture : `connect <tcp|udp> <hôte> <port>` (id dans la clé `sock`), `send <texte>`, `close` ; `on-socket-data` ajoute `texte|` à la clé `net`, `on-socket-closed` met `closed` à `1`.

- [ ] **Step 1: Tests**
  - `inbox.rs` : `udp_datagrams_are_not_joined` — `socket_data(1, b"a", false)`, `socket_data(1, b"b", false)` → deux éléments ; `socket_data(2, b"a", true)` ×2 → un seul `ab`. `a_socket_and_a_program_with_the_same_id_wait_apart` — 1 Mio pour `Source::Program(1)` ne fait pas attendre `wait_room(Source::Socket(1))`.
  - `host.rs` (serveur `TcpListener`/`UdpSocket` du test sur `127.0.0.1:0`) :
    - `a_connection_talks_both_ways` — `network:localhost` ; serveur d'écho TCP ; `connect tcp 127.0.0.1 <port>`, `send hi` ; `settle` jusqu’à ce que `net` vaille `hi|` ; `close` ; le serveur lit la fin du flux.
    - `a_connection_needs_its_permission` — sans autorisation : `connect tcp 127.0.0.1 …` est `Denied` et mentionne `network:localhost` ; `connect tcp example.invalid 80` est `Denied` et mentionne `network:example.invalid`.
    - `the_peer_closing_is_told` — le serveur accepte puis ferme → `closed == "1"`.
    - `a_stopped_plugin_closes_its_connections` — connecté, puis `drop(plugin)` → le serveur lit la fin du flux en moins de 2 s.
    - `udp_datagrams_arrive_one_by_one` — serveur UDP qui renvoie `a` puis `b` en deux datagrammes, sans `deliver` entre les deux → `net == "a|b|"`.
    - `sixteen_connections_at_most` — 16 `connect` réussissent, le 17ᵉ rend l'erreur `too_many_connections`.
  - `host.rs` (fonction pure, `#[cfg(test)]` dans `host.rs`) : `a_named_host_cannot_reach_this_computer` — `reachable(network:["exemple.com"], "exemple.com", 127.0.0.1:80) == false`, `== true` pour `93.184.216.34:80` ; avec `network:["exemple.com", "localhost"]` → `true` pour `127.0.0.1` ; `reachable(network:["localhost"], "localhost", 10.0.0.1:80) == false` ; `full` → `true` partout.
- [ ] **Step 2: Lancer** `cargo test -p absinthe-plugins` — Expected : échec de compilation puis, une fois le WIT et les signatures posés avec des corps vides, échec des tests.
- [ ] **Step 3: Implémenter** `socket.rs` sur le modèle de `process.rs` (fil de lecture de 64 Kio, `wait_room(Source::Socket(id))` après chaque dépôt ; TCP par `TcpStream::connect_timeout` sur la première adresse qui répond ; UDP par `UdpSocket::bind` sur l'adresse non spécifiée de la même famille puis `connect`), puis `connect`/`send`/`close` dans l'hôte et la livraison des deux nouveaux éléments dans `Plugin::deliver` (budget `ACTIVATE`).
- [ ] **Step 4: Lancer** `cargo test -p absinthe-plugins` et `cargo test -p absinthe-i18n` — Expected : PASS ; `examples.rs` compile toujours Runner.
- [ ] **Step 5: Commit** `feat(plugins): connexions tcp et udp`

### Task 4: Exemple — Runner parle à un port local

**Files:**
- Modify: `examples/plugins/runner/absinthe-plugin.toml`, `examples/plugins/runner/src/lib.rs`, `examples/plugins/runner/README.md`
- Test: `crates/plugins/tests/examples.rs`

**Interfaces:**
- Manifeste : `[permissions] network = ["localhost"]` (en plus de l'existant) ; commande `seoloon.runner.connect`, « Runner: connect to a local port… ».
- `connect` : `pick("Port", ["30120", "8080", "3000"])` → `connect(tcp, "127.0.0.1", port)` ; `on-socket-data` → `log` du texte reçu ; `on-socket-closed` → `notify` « The connection closed. » ; sans choix → « Cancelled. » ; refus → le texte de l'erreur.

- [ ] **Step 1: Test** — `examples.rs` attend 5 commandes pour Runner ; `connect` sans sélecteur (le `Fake` de `examples.rs` répond `None` à `pick`) rend `Ok("Cancelled.")`.
- [ ] **Step 2: Lancer** `cargo test -p absinthe-plugins --test examples` — Expected : FAIL (4 commandes).
- [ ] **Step 3: Implémenter**, rebâtir `Cargo.lock` de l'exemple s'il bouge.
- [ ] **Step 4: Lancer** le même test — Expected : PASS. Remettre `examples/plugins/notes-panel/Cargo.lock` s'il a bougé (`git checkout --`).
- [ ] **Step 5: Vérifier dans l'app** (build de dev, données dans le dossier temporaire de la session, Runner installé depuis son dossier avec `network:localhost` accordé) : un `TcpListener` local (PowerShell `System.Net.Sockets.TcpListener` sur 30120 qui écrit une ligne) ; « Runner: connect to a local port… » → 30120 → la ligne apparaît dans `plugin.log`, puis « The connection closed. » s'affiche. Refuser `network:localhost` sur la page de Runner → la commande rend le refus.
- [ ] **Step 6: Commit** `feat(exemples): Runner se connecte a un port local`

### Task 5: Guide

**Files:**
- Modify: `docs/book/src/plugins-write.md`, `docs/book/src/plugins-use.md`

- [ ] **Step 1: Écrire** — `plugins-write.md` : section « Connections » (`connect`/`send`/`close`, les deux exports, TCP collé / UDP datagramme par datagramme, limites, règle des hôtes nommés qui pointent vers cet ordinateur) ; section « Files and sockets from your language's standard library » (les chemins `/project` en lecture seule, `/home`, `/disk/<lettre>` ou `/disk`, ce que chaque autorisation ouvre, pas de DNS sans `full`, une lecture qui bloque compte dans le temps de l'appel : les connexions longues passent par `connect`) ; `fetch` en HTTP vers `localhost`. `plugins-use.md` : ce que veulent dire `network:localhost`, `fs:home:*`, `fs:any:*` (y compris l'écriture des réglages Git des projets du dossier).
- [ ] **Step 2: Vérifier** `cargo test -p absinthe-i18n` (aucun texte d'interface ajouté ici) — Expected : PASS.
- [ ] **Step 3: Commit** `docs(plugins): connexions, disque et reseau`
