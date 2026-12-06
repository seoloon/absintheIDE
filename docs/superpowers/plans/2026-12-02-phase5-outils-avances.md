# Phase 5 — Docker, bases de données, SSH et développement distant : plan d'implémentation

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.
>
> **Révisé le 2026-12-04 par l'assistant pendant l'absence de l'auteur** (règle de révision, `README.md`). Conception :
> `docs/superpowers/specs/2026-12-04-phase5-outils-avances-design.md` (à valider par l'auteur). Les décisions marquées
> *(choix de l'assistant)* sont à confirmer. **Prérequis : Phases 3 et 4 faites** (`absinthe_core::process`,
> `GitRunner`, détection du projet et services Compose, `CompletionSource` et intégration du shell, recherche, palette ;
> `src-tauri/src/secrets.rs` et `keyring`, confirmation par empreinte, `SessionManager` et copies de session des
> agents). Découpage d'exécution proposé : 5a = Tasks 1–2 (Docker), 5b = Tasks 3–7 (bases de données, bases de test,
> environnements), 5c = Tasks 8–12 (SSH et distant), 5d = Task 13 (mesures).

**Goal:** Gérer Docker et Docker Compose, explorer et interroger PostgreSQL, MySQL/MariaDB, SQLite et Redis (localement, à distance, par tunnel SSH), créer des bases de test par Docker, basculer d'environnement, et travailler sur une machine distante en SSH presque comme en local (fichiers, édition, terminal, Git, recherche, tâches, processus, language servers, agents).

**Architecture:** Trois crates sans Tauri, ressources détenues par le cœur (ADR 0002). `absinthe-docker` : **API du moteur par `bollard`** pour l'état, les événements, les journaux, les statistiques, le pilotage et `exec` ; **commande `docker` de l'utilisateur** pour Compose, `pull`, `login` et la résolution du contexte. `absinthe-db` : **pilotes natifs en protocole texte** (`tokio-postgres`, `mysql_async`, `rusqlite` intégré, `redis`, TLS `rustls`) derrière `DbDriver` / `DbSession`, résultats en flux avec pause et annulation, classement des instructions (`sqlparser`) pour confirmer les destructrices. `absinthe-remote` : **`russh` + `russh-sftp`** (une connexion multiplexée, configuration OpenSSH lue par l'IDE, agent, clés, `known_hosts` strict, reconnexion), **sans programme installé à distance**. Socle : un **hôte de projet** (`ProjectHost { fs, exec, pty, launcher }`) par `Workspace` remplace le `Fs` global, de sorte que documents, explorateur, surveillance, LSP, DAP, Git, recherche, tâches, terminaux et agents marchent à distance sans être réécrits.

**Tech Stack:** `bollard` · `tokio-postgres` · `mysql_async` · `rusqlite` (`bundled`) · `redis` · `rustls` (fournisseur `ring`) · `sqlparser` · `russh` · `russh-sftp` · `keyring` (Phase 4) · `@codemirror/lang-sql` · cscl-ui · CLI `docker` de l'utilisateur.

**Spec:** cahier §8, §9 (et §3.3, §11, §12, §15) ; `docs/superpowers/specs/2026-12-04-phase5-outils-avances-design.md`.

## Global Constraints

- **Secrets** : trousseau seulement (`secrets.rs` de la Phase 4) — mots de passe de BDD, phrases secrètes, mots de passe SSH (mémorisation décochée par défaut), identifiants des bases de test ; fichiers de configuration = références ; jamais dans un journal, l'historique des requêtes (littéraux `PASSWORD '…'`, `IDENTIFIED BY`, `AUTH`, URL masqués), une trace, ni renvoyés à l'interface. Test `secrets::never_written_to_disk` (valeurs sentinelles cherchées dans tous les fichiers écrits par la suite de tests).
- **SSH** : `known_hosts` de l'utilisateur ; empreinte inconnue → carte (SHA-256, type) et confirmation ; **changée → refus sans contournement** (commande `ssh-keygen -R` affichée) ; chaque saut de `ProxyJump` vérifié ; pas de `ForwardAgent` ; redirections et tunnels sur `127.0.0.1` seulement.
- **Destructif toujours montré et confirmé** : `DROP`, `TRUNCATE`, `DELETE`/`UPDATE` sans `WHERE`, `ALTER … DROP` (toute connexion, sans « ne plus demander ») ; toute écriture sur une connexion « production » ; rien d'autre que la lecture sur une connexion « lecture seule » (appliquée aussi par le serveur) ; Redis `FLUSHALL`/`FLUSHDB`/suppressions en masse ; suppression de conteneur, volume, réseau, image, `compose down` (nommés) ; fichier distant changé depuis son ouverture → confirmation avec diff ; arrêt de processus distant. Les nettoyages ne touchent **que** les ressources étiquetées `dev.absinthe.managed=1`.
- **Installation** : Docker, OpenSSH, clients de BDD, outils distants ne sont jamais installés en silence : commande exacte affichée, confirmée, terminal visible. Pilotes de BDD compilés dans l'IDE (clé en main). Aucun programme copié sur la machine distante (hors scripts d'intégration du shell dans `~/.cache/absinthe/`).
- **Réseau** : aucune connexion Docker, BDD ou SSH au démarrage de l'IDE ; tout s'ouvre par une action. Requêtes jamais réécrites (pas de `LIMIT` ajouté).
- **Processus et ressources** : `absinthe_core::process` (Job Windows, `CREATE_NO_WINDOW`, `kill_on_drop`) ; connexions, requêtes, suivis de journaux, tunnels, redirections détenus par le cœur, indépendants des fenêtres ; jamais de verrou `Core` pendant un `await` ; commandes Tauri `async`. Fermeture : `ConfirmClose` nomme bases de test temporaires (supprimées), documents distants hors ligne non enregistrés (gardés dans `<données>/remote/unsaved/`).
- **Confiance** : fichier Compose d'un dépôt jamais vu sur cette machine → confirmation (services, images, ports, montages) mémorisée par empreinte (mécanisme de `run.toml`) ; environnements, connexions et profils dans `<config>` / `<données>`, jamais dans le dépôt.
- **Chemins distants** : POSIX ; `\` normalisé en `/` à la frontière de `RemoteFs` / `Exec` distants (piège `Path::join` sous Windows) ; clé de document = (hôte, chemin) ; URI de projet `ssh://<profil>/<chemin>`.
- **Budgets** (conception §9, *proposés par l'assistant*) : démarrage + < 10 ms ; événement Docker → liste < 150 ms ; journaux 10 000 lignes/s à 60 i/s ; premier lot → affiché < 50 ms ; grille 100 000 × 30 à 60 i/s ; 10 M de lignes : cœur < 64 Mio, annulation < 500 ms ; schéma de 5 000 tables < 300 ms ; fichier distant 100 Kio ouvert / enregistré < 300 ms (lien 50 ms) ; reconnexion < 5 s ; < 15 Mo par connexion SSH ; installateur + < 15 Mo.
- **Interface** : chaque action a une entrée visible et son raccourci dans l'infobulle, les menus et « Réglages » (`BINDINGS`) ; menus contextuels cscl-ui sur chaque nœud, ligne, cellule, conteneur, hôte, processus, port (raccourcis en touches) ; raccourcis sûrs sur AZERTY : `Ctrl+Maj+D` Bases de données, `Ctrl+Maj+U` Docker, `Ctrl+Maj+H` SSH et distant, `Ctrl+Entrée` / `Ctrl+Maj+Entrée` exécuter (éditeur SQL), `Ctrl+F2` arrêter la requête. Français ; jamais « CoreSys ».
- **Fidélité jet-01** : `Data.png` (disposition « Données »), `Welcome.png` (« Se connecter en SSH », projets distants, services), `Palette.png` (groupe Environnements), clair et sombre ; méthode de `HANDOFF.md` (captures 1440×900 comparées, chaque écart corrigé). Panneau SSH sans maquette : composé des mêmes éléments, captures soumises à l'auteur.
- **Tests sans les ressources de l'auteur** : jamais `~/.ssh` de l'auteur (`HOME`/`USERPROFILE` temporaires), jamais ses conteneurs (filtre strict `dev.absinthe.test=1`) ; Docker Desktop (installé, arrêté) peut être démarré pour les vérifications et arrêté ensuite si l'assistant l'a démarré ; tests Docker / serveurs réels `#[ignore]` lancés par `ABSINTHE_TEST_DOCKER=1`.
- Hors phase (conception §1) : projet dans un conteneur (devcontainers), Kubernetes, édition des cellules, diagramme ER, autres moteurs, SQLite distant, hôtes distants Windows, serveur distant installé, `ForwardAgent`, X11, clés FIDO / GSSAPI, Linux client.

## Review Focus

1. **Connexion SSH coupée pendant l'édition d'un fichier distant** → document gardé, « hors ligne », enregistré à la reconnexion si le fichier distant n'a pas changé, sinon confirmation avec diff ; rien de perdu, même en quittant. → tests `remote::disconnect_keeps_dirty_doc` (Task 11), `remote::changed_remote_file_needs_confirmation` (Task 10).
2. **Résultat énorme** (millions de lignes) → flux en pause au-delà de ce qui est affiché, mémoire bornée, annulation. → test `db::large_result_is_streamed_and_cancellable` (Task 3).
3. **Port déjà occupé au provisionnement** → port libre choisi et indiqué, publié sur `127.0.0.1`. → tests `provision::picks_free_port_when_default_taken`, `provision::binds_loopback_only` (Task 7).
4. **Agents SSH** : agent OpenSSH de Windows (pipe nommé), Pageant, `SSH_AUTH_SOCK` macOS. → test `ssh::agent_auth` (Task 9, agent de test) ; Pageant et Trousseau dans `docs/checklists/phase5.md`.
5. **Moteur Docker qui redémarre pendant la diffusion des journaux** → reconnexion, reprise sans doublon ni trou (`since`), pas de panneau figé. → test `docker::log_stream_reconnects` (Task 1).
6. **Instruction destructrice** (`DELETE` sans `WHERE` caché dans un script, `DROP` après un commentaire, `$$…$$`) → classée et confirmée ; lecture seule refusée. → tests `sql::classifies_destructive_statements`, `sql::split_respects_strings_comments_dollar_quotes` (Task 3), `db::read_only_enforced_by_server` (Task 4).
7. **Empreinte d'hôte inconnue ou changée** → confirmation / refus sans contournement. → tests `ssh::unknown_host_requires_confirmation`, `ssh::changed_host_key_is_refused`, `ssh::proxy_jump_checks_each_hop` (Task 9).
8. **Nettoyage Docker** → seules les ressources étiquetées par l'IDE sont touchées. → tests `provision::cleanup_only_touches_managed_resources` (Task 7), `docker::remove_requires_named_confirmation` (Task 2).
9. **Secrets** → jamais sur disque, ni dans l'historique, ni renvoyés à l'interface. → tests `secrets::never_written_to_disk` (Task 5), `history::masks_secret_literals` (Task 3), `env::warns_when_dotenv_not_ignored` (Task 7).
10. **Socle d'hôte** : le local ne change pas ; deux projets (local et distant) ouverts ensemble sans mélange de chemins. → tests existants verts, `host::same_path_on_two_hosts_is_two_documents`, `host::remote_paths_never_use_backslash` (Task 8).
11. **`RemoteFs` = `LocalFs`** pour le contrat du trait. → test `remote::fs_contract` (même suite que `LocalFs`, Task 10).
12. **Language server distant** : URI traduites, `didOpen` renvoyé après reconnexion. → tests `remote::uri_translation_roundtrip` (Task 10), `remote::lsp_reopens_documents_after_reconnect` (Task 11).
13. **Autocomplétion Docker du terminal** → aucune commande lancée pour compléter. → test `docker_completion::reads_snapshot_never_spawns` (Task 2).

---

### Task 1: Crate `absinthe-docker` — détection, moteur, événements, journaux — 5a

**Files:**
- Create: `crates/docker/{Cargo.toml,src/lib.rs,src/detect.rs,src/engine.rs,src/watch.rs,src/logs.rs,src/compose.rs,src/model.rs}`, `crates/docker/tests/{fake_engine.rs,engine.rs,detect.rs}`, `docs/adr/0009-docker-bdd-distant.md`
- Modify: `Cargo.toml` (membre `crates/docker`), `THIRD_PARTY_LICENSES.md`

**Interfaces:**
- `detect` : `DetectEnv { docker_host: Option<String>, cli: Option<PathBuf>, home: PathBuf, os }` ; `detect(env) -> DockerState = Running { version, context, endpoint } | Stopped { app: Option<StartHint> } | NotInstalled | CliMissing { endpoint } | Error { message }` ; point d'accès : `DOCKER_HOST` → `docker context inspect --format '{{json .Endpoints.docker}}'` (délai 5 s) → défauts par système (conception §2.2) ; `StartHint` : chemin de `Docker Desktop.exe` (`%LOCALAPPDATA%\Programs\DockerDesktop`, `%ProgramFiles%\Docker\Docker`), `open -a Docker`, OrbStack, `colima start` ; `install_command(os) -> Vec<String>` (`winget install -e --id Docker.DockerDesktop`, `brew install --cask docker`).
- `model` : `DockerSnapshot { containers: Vec<Container { id, name, image, state, status, ports: Vec<Port { private, public, ip }>, labels, compose: Option<(project, service)>, created }>, images, volumes, networks }`, `Stats { id, cpu_percent, mem_bytes }`, `LogLine { ts, stream: Out|Err, text }` (`serde`, `#[serde(tag = "kind")]` pour les erreurs).
- `engine` : `Engine::connect(endpoint) -> Result<Engine, DockerError>` (pipe nommé, socket Unix, `tcp://` ; `ssh://` → `DockerError::NeedsSshConnection`) ; `snapshot()`, `events()`, `act(Target, Action)`, `logs(id, since, follow)`, `stats_once(ids)`, `exec_tty(id, shell, size) -> ExecTty { reader, writer, resize }` (essaie `bash` puis `sh`), `inspect(target) -> serde_json::Value`.
- `watch::Watcher` : tient l'instantané ; `/events` regroupé 200 ms, un rechargement en vol au plus ; flux coupé → `Stopped` puis reconnexion 1, 2, 4… 30 s ; publie par un `EventSink`.
- `logs::Follower` : tampon circulaire de 10 000 lignes par conteneur ; reprise avec `since = dernier horodatage` et suppression des lignes déjà vues (même horodatage + texte).
- `compose` : `files(profile)` (de `ProjectProfile`), `command(file, project, ComposeAction::{Up{services}, Stop, Restart, Down{volumes}, Logs}) -> Vec<String>` (commande exacte affichée puis lancée), `services(file_text) -> Vec<String>`.

- [ ] **Step 0 (revérification) :** version de `bollard` (pipe nommé Windows, transport personnalisé pour la Task 12, `since` des journaux en secondes ou nanosecondes), sortie de `docker context inspect` sur cette machine ; corriger la conception si besoin ; sources et date dans l'ADR 0009.
- [ ] **Step 1:** faux moteur (serveur HTTP de test sur un port local qui sert `/containers/json`, `/images/json`, `/volumes`, `/networks`, `/events` coupable, `/containers/{id}/logs` horodatés) ; tests `detect::docker_host_wins`, `detect::default_endpoints_per_os`, `detect::stopped_when_cli_present_and_engine_silent`, `engine::snapshot_groups_compose_by_label`, `watch::event_burst_reloads_once`, `compose::command_lines`, `compose::services_from_yaml` → échouent → code → passent.
- [ ] **Step 2 (Review Focus 5) :** `docker::log_stream_reconnects` (le faux moteur coupe `/logs` et `/events`, revient ; aucune ligne en double, aucune perdue, état `Stopped` puis `Running`) → passe.
- [ ] **Step 3:** test d'intégration `#[ignore]` (`ABSINTHE_TEST_DOCKER=1`) : conteneur `alpine` étiqueté `dev.absinthe.test=1` créé, journaux suivis, `exec_tty` (`echo`), arrêt, suppression ; lancé si le moteur répond (Docker Desktop démarré par l'assistant et arrêté ensuite s'il ne tournait pas).
- [ ] **Step 4:** ADR 0009 (statut « proposé (assistant) ») : Docker hybride API + CLI, pilotes BDD natifs en protocole texte, `russh` sans programme distant, hôte de projet.
- [ ] **Step 5:** les 4 commandes (`cargo test --workspace`, `cargo clippy --workspace --all-targets -- -D warnings`, `pnpm -C ui typecheck`, `pnpm -C ui test`) ; **Commit** `feat(docker): detection, api du moteur, evenements et journaux en flux`

### Task 2: Docker dans l'IDE — panneau, journaux, terminal, Compose, autocomplétion — 5a

**Files:**
- Create: `src-tauri/src/docker.rs`, `crates/docker/src/completion.rs`, `ui/src/docker/{dockerStore.ts,dockerStore.test.ts,DockerPanel.tsx,ContainerRow.tsx,ComposeGroup.tsx,ImagesTab.tsx,VolumesTab.tsx,NetworksTab.tsx,LogsPanel.tsx,DockerStatus.tsx,confirmRemove.ts}`
- Modify: `crates/core/src/{events.rs,registry.rs (panneaux dockerPanel, dockerLogs)}`, `crates/core/src/terminal/*` (terminal alimenté par un `ExecTty`), `src-tauri/src/{lib.rs,state.rs,quit.rs}`, `crates/project/src/complete/sources.rs` (marqueurs `known: docker …`), `ui/src/workbench/{ActivityBar.tsx,keymap.ts,Workbench.tsx}`, `ui/src/palette/*`, `ui/src/lib/core.ts`

**Interfaces:**
- Commandes et événements : conception §7 (ligne Docker). `docker_act` refuse `remove` sans le jeton de confirmation renvoyé par la boîte (nom affiché) ; `compose_run` vérifie la confiance du fichier (empreinte, mécanisme de `run.toml`) avant le premier `up`.
- `DockerCompletion: CompletionSource` : lit `Watcher::snapshot()` ; conteneurs (en marche d'abord pour `exec`, `logs`, `stop`), images, volumes, réseaux, contextes, services Compose ; instantané absent → une lecture API en arrière-plan, rien pour cette frappe. Source `SshHosts` (hôtes de `~/.ssh/config`, Task 9) branchée plus tard sur le même point.
- UI (maquette `Data.png`, colonne droite) : « DOCKER » + badge d'état (« Engine actif » / Arrêté / Absent, avec « Démarrer Docker Desktop » / « Installer Docker Desktop » : commande affichée, confirmation, terminal visible) ; onglets Conteneurs / Images / Volumes / Réseaux ; groupes « COMPOSE · <projet> n/m » puis « AUTRES » ; ligne nom + `image · port → port`, CPU % (statistiques 2 s, visibles seulement), bouton arrêter / démarrer ; « Logs · <conteneur> » + « Suivre » (lots 50 ms, ANSI rendu, recherche) ; terminal `exec` dans un panneau terminal du cœur.
- Menus contextuels : conception §2.4 ; « Supprimer » → boîte cscl-ui qui nomme l'objet (case volumes anonymes décochée) ; `compose down` nomme les conteneurs ; `down -v` option explicite nommant les volumes.
- Palette : « Démarrer / Arrêter <service> », « Journaux de <conteneur> », « Ouvrir un terminal dans <conteneur> » ; raccourci `dockerPanel` (`Ctrl+Maj+U`).

- [ ] **Step 1 (Review Focus 8, 13) :** tests `docker::remove_requires_named_confirmation`, `docker_completion::reads_snapshot_never_spawns` (aucun processus créé pendant la complétion : compteur du lanceur), `docker_completion::running_containers_first_after_exec`, `compose::untrusted_file_needs_confirmation`, `events::docker_events_serialize_with_kind`, TS `dockerStore::groups_compose_and_counts_running` → échouent → code → passent.
- [ ] **Step 2:** glue, panneaux, menus, palette, raccourci ; journaux et `exec` vérifiés avec le faux moteur.
- [ ] **Step 3: Vérifier** (instance isolée, pilote CDP, `HANDOFF.md`) : moteur arrêté → état et boutons ; Docker Desktop démarré → pile Compose de test (`crates/docker/tests/compose/compose.yaml`, étiquetée test) : `up`, journaux suivis, terminal `exec`, arrêt, suppression confirmée ; `docker logs ` + suggestions dans un terminal ; capture 1440×900 de la colonne droite comparée à `Data.png` (clair, sombre), chaque écart corrigé ; ressources de test supprimées.
- [ ] **Step 4:** les 4 commandes ; **Commit** `feat(docker): panneau docker, journaux, terminal dans un conteneur, compose et autocompletion`

### Task 3: Crate `absinthe-db` — socle, SQLite, flux, classement des instructions, historique — 5b

**Files:**
- Create: `crates/db/{Cargo.toml,src/lib.rs,src/driver.rs,src/profile.rs,src/result.rs,src/sqlite.rs,src/sql.rs,src/history.rs,src/export.rs}`, `crates/db/tests/{sqlite.rs,sql.rs,history.rs,export.rs}`
- Modify: `Cargo.toml` (membre `crates/db`), `THIRD_PARTY_LICENSES.md`

**Interfaces:**
- `driver` : `DbDriver`, `DbSession`, `Cancel`, `Dialect = Postgres | MySql | MariaDb | Sqlite` (conception §5) ; `Node { path, kind: Database|Schema|Folder(Tables|Views|Functions|Sequences|Triggers)|Table|View|Function|Column, label, detail, count }` ; `TableInfo { columns: Vec<ColumnInfo { name, ty, nullable, default, pk }>, indexes, foreign_keys: Vec<Fk { columns, target, target_columns }>, ddl }`.
- `profile` : `Profile { id, name, engine, host, port, database, user, secret: Option<String /* référence */>, ssl: SslMode, ca: Option<PathBuf>, ssh: Option<String /* profil SSH */>, path: Option<PathBuf>, redis_db, read_only, production, color }` ; `parse_url(url) -> (Profile, Option<String /* mot de passe, part au trousseau */>)` ; `load/save(<config>/db/connections.toml)` — refuse d'écrire un champ secret.
- `result` : `QueryHandle { id, state: watch<QueryState { Running | Paused { rows } | Done { rows, affected, duration } | Cancelled | Failed { message, position } }> }` ; `BatchSink` (lots de 500 lignes ou 16 ms) ; `more(n)` / `all(cap)` ; pause = ne plus lire le flux ; plafond 64 Mio par résultat, cellule 1 Mio (au-delà `Cell::Truncated`) ; fermeture après 10 min en pause.
- `sqlite` : `rusqlite` (`bundled`) dans `spawn_blocking`, `interrupt()` pour annuler, `mode=ro` en lecture seule, introspection `sqlite_schema` + `pragma table_info/index_list/foreign_key_list`.
- `sql` : `split(dialect, text) -> Vec<Stmt { range, kind }>` (`sqlparser`, repli lexical : chaînes, commentaires `--` `/* */` `#`, `$tag$…$tag$`, guillemets inverses) ; `classify -> StmtKind = Read | Write | Ddl | Destructive { reason } | Transaction | Other` (conception §3.4 ; inconnu → `Write`) ; `statement_at(text, cursor)` ; `mask_secrets(stmt)`.
- `history` : `<données>/db/history.sqlite` ; `record(conn, stmt_masked, at, duration, rows, status)`, `search(conn, filter, limit)` ; 10 000 entrées par connexion.
- `export` : `write(rows, columns, Format::{Csv, Json, Markdown}, sink)` en flux (CSV RFC 4180, `NULL` vide ou `\N` selon réglage).

- [ ] **Step 0 (revérification) :** `sqlparser` (positions des instructions, dialectes), `rusqlite` (`bundled`, interruption), `rustls` + `ring` qui compile sous Windows sans CMake/NASM.
- [ ] **Step 1 (Review Focus 6) :** tests `sql::split_respects_strings_comments_dollar_quotes`, `sql::classifies_destructive_statements` (`DELETE FROM t;`, `UPDATE t SET a=1;`, `DROP TABLE`, `TRUNCATE`, `ALTER TABLE t DROP COLUMN`, `/* where */ DELETE FROM t`, `DELETE … WHERE` = `Write`, fonction inconnue = `Write`), `sql::statement_at_cursor`, `profile::url_parsing_extracts_password`, `profile::save_refuses_secret_fields` → échouent → code → passent.
- [ ] **Step 2 (Review Focus 2) :** SQLite : `db::large_result_is_streamed_and_cancellable` (CTE récursive de 10 millions de lignes : 1 000 reçues, flux en pause, mémoire du résultat < plafond, annulation < 500 ms, résultat partiel marqué « annulée »), `sqlite::introspection_tables_columns_fks`, `sqlite::read_only_mode_refuses_writes`, `sqlite::multiple_statements_multiple_results`, `export::csv_quotes_and_nulls`, `history::masks_secret_literals` → passent.
- [ ] **Step 3:** les 4 commandes ; **Commit** `feat(db): socle des bases de donnees, sqlite, resultats en flux, instructions classees, historique`

### Task 4: Pilotes PostgreSQL, MySQL/MariaDB, Redis — 5b

**Files:**
- Create: `crates/db/src/{postgres.rs,mysql.rs,redis_kv.rs,tls.rs}`, `crates/db/tests/{servers.rs,redis.rs}`, `crates/db/tests/fixtures/*.sql`
- Modify: `crates/db/{Cargo.toml,src/lib.rs}`, `THIRD_PARTY_LICENSES.md`

**Interfaces:**
- `postgres` : `tokio-postgres` + `tokio-postgres-rustls` ; exécution par `simple_query_raw` (texte formaté par le serveur, plusieurs instructions, flux) ; `CancelToken` ; lecture seule par `options=-c default_transaction_read_only=on` ; introspection `pg_catalog` (schémas, tables avec compte, vues, fonctions, séquences, déclencheurs, colonnes, index `pg_get_indexdef`, clés étrangères, DDL reconstruit) ; position d'erreur du serveur → `Failed { position }` ; `explain` → `EXPLAIN (FORMAT JSON)`.
- `mysql` : `mysql_async` (rustls) ; `query_iter` en flux (protocole texte) ; annulation `KILL QUERY <connection_id>` par une seconde connexion ; lecture seule `SET SESSION TRANSACTION READ ONLY` ; `information_schema` ; `SHOW CREATE TABLE` ; MariaDB détecté par la version (dialecte `MariaDb`, même pilote).
- `tls` : `SslMode::{Disable, Prefer, Require, VerifyFull}` + autorité facultative ; `verify-full` par défaut pour un hôte distant sans tunnel.
- `redis_kv` : `scan(pattern, cursor, count)` (jamais `KEYS`), `value(key) -> RedisValue { String | Hash | List | Set | ZSet | Stream, ttl, size }` (1 000 premiers éléments), `command(argv) -> Resp`, `classify(argv) -> Read | Write | Destructive { reason }` (table des commandes ; `FLUSHALL`, `FLUSHDB`, `DEL`/`UNLINK` > 10 clés, `CONFIG SET`, `SHUTDOWN`, `SCRIPT FLUSH`).

- [ ] **Step 0 (revérification) :** `tokio-postgres::simple_query_raw` (flux, versions), `mysql_async::query_iter` (lecture paresseuse, pause par contre-pression), `redis` (rustls, RESP3).
- [ ] **Step 1:** tests unitaires `redis_kv::classify_destructive_commands`, `redis_kv::keys_refused_scan_used`, `tls::remote_host_defaults_to_verify_full` → échouent → code → passent.
- [ ] **Step 2 (Review Focus 2, 6) :** tests d'intégration `#[ignore]` (`ABSINTHE_TEST_DOCKER=1`) sur conteneurs `postgres:17-alpine`, `mysql:8.4`, `mariadb:11`, `redis:7-alpine` étiquetés `dev.absinthe.test=1`, ports `127.0.0.1` éphémères : `db::large_result_is_streamed_and_cancellable` (`generate_series` 10 M ; MySQL : CTE récursive), `db::read_only_enforced_by_server` (une écriture envoyée malgré tout est refusée par le serveur), `db::any_type_displays_as_server_text` (énumération, tableau, `numeric`, `jsonb`, `interval`, `timestamptz`), `db::introspection_matches_fixture`, `db::error_position_reported`, `redis::scan_and_typed_values` → passent ; conteneurs supprimés à la fin.
- [ ] **Step 3:** les 4 commandes ; **Commit** `feat(db): pilotes postgresql, mysql/mariadb et redis en flux, lecture seule appliquee par le serveur`

### Task 5: Bases de données dans l'IDE — connexions, secrets, explorateur, structure — 5b

**Files:**
- Create: `src-tauri/src/db.rs`, `ui/src/db/{dbStore.ts,dbStore.test.ts,DbExplorer.tsx,ConnectionNode.tsx,ConnectionDialog.tsx,TableStructure.tsx,ConfirmStatement.tsx}`, `crates/db/src/detect.rs`, `crates/db/tests/detect.rs`, `src-tauri/tests/secrets_on_disk.rs`
- Modify: `crates/core/src/{events.rs,registry.rs (panneaux dbExplorer, dbTable),settings.rs}`, `src-tauri/src/{lib.rs,state.rs,secrets.rs,quit.rs}`, `ui/src/files/*` (menu « Ouvrir dans Bases de données » sur un fichier SQLite), `ui/src/workbench/{ActivityBar.tsx,keymap.ts}`, `ui/src/palette/*`, `ui/src/lib/core.ts`

**Interfaces:**
- `DbManager` (dans `src-tauri/src/db.rs`, appuyé sur le crate) : connexions par console + une pour l'explorateur, détenues par le cœur ; fermées après 10 min sans usage ; tunnel SSH demandé à la Task 12 (`ssh: Some` → `DbError::SshNotReady` jusque-là) ; `db_execute` classe chaque instruction et, si une confirmation est due (conception §3.4), émet `DbConfirm { request, stmt, reason, production }` et attend la réponse (jamais de délai ; aucune touche n'accepte par défaut).
- Secrets : `db/<id>` dans le trousseau ; `ConnectionDialog` envoie le mot de passe une fois au cœur (`db_set_secret`), ne le relit jamais ; URL affichée masquée.
- `detect` : `DATABASE_URL` / `REDIS_URL` de `.env*`, services Compose d'images connues, fichiers SQLite (en-tête) → suggestions « Ajouter la connexion ».
- UI (maquette `Data.png`, colonne gauche) : « BASES DE DONNÉES » + « + » ; arbre paresseux (point d'état, badges `PG 17 · DOCKER`, `REDIS`, `SQLITE`, `SSH · LECTURE`, `TEST`, compte des tables) ; projet courant d'abord, « Autres » ; « Créer une base de test » + texte (branché en Task 7, absent avant : cahier §15) ; `TableStructure` (colonnes, index, clés étrangères cliquables, DDL) ; menus contextuels (conception §3.5 : tout SQL généré est **écrit dans une console**, jamais exécuté en caché) ; `ConfirmStatement` (instruction en police fixe, raison, connexion et badge production).
- Raccourci `dbPanel` (`Ctrl+Maj+D`) ; palette « Ouvrir une console SQL sur <connexion> ».

- [ ] **Step 1 (Review Focus 9) :** tests `secrets::never_written_to_disk` (valeurs sentinelles saisies comme mots de passe de BDD et de base de test ; tous les fichiers sous `<config>`, `<données>` et le dossier temporaire de la suite analysés), `detect::dotenv_and_compose_suggestions`, `db::destructive_waits_for_confirmation`, `db::read_only_connection_refuses_before_sending`, TS `dbStore::tree_lazy_load_and_badges` → échouent → code → passent.
- [ ] **Step 2:** glue, explorateur, dialogue de connexion (formulaire, « Coller une URL », « Tester »), structure, menus, palette.
- [ ] **Step 3: Vérifier** : connexion SQLite sur une copie de base du scratchpad, arbre, structure ; si Docker tourne, Postgres de test : arbre, badges ; capture 1440×900 de la colonne gauche comparée à `Data.png` (clair, sombre), chaque écart corrigé.
- [ ] **Step 4:** les 4 commandes ; **Commit** `feat(db): connexions et secrets, explorateur des bases et structure des tables`

### Task 6: Éditeur SQL, grille de résultats, historique, export, explication — 5b

**Files:**
- Create: `ui/src/db/{SqlEditor.tsx,sqlCompletion.ts,sqlCompletion.test.ts,ConnectionChip.tsx,ResultsPanel.tsx,ResultGrid.tsx,gridModel.ts,gridModel.test.ts,CellViewer.tsx,HistoryPanel.tsx,ExplainView.tsx}`
- Modify: `ui/package.json` (`@codemirror/lang-sql`), `crates/core/src/registry.rs` (panneaux sqlConsole, dbResults), `src-tauri/src/db.rs` (consoles dans `<données>/db/consoles/`, association fichier → connexion dans `<données>/projects/<empreinte>/db.toml`), `ui/src/editor/EditorPanel.tsx` (en-tête de connexion sur un `.sql`), `ui/src/workbench/{keymap.ts,TitleRow.tsx (disposition « Données »)}`, `ui/src/dock/*`

**Interfaces:**
- `SqlEditor` : `@codemirror/lang-sql` (dialecte de la connexion), `sqlCompletion` depuis le cache de schéma du cœur (tables, colonnes, alias de la requête), instruction courante soulignée, erreur positionnée ; puce de connexion « <connexion> · <schéma> » (maquette) ; bouton accent « Exécuter » + `Ctrl ↵` en touches, menu (Exécuter tout le fichier `Ctrl+Maj+Entrée`, Expliquer, Expliquer et analyser) ; « Arrêter » (`Ctrl+F2`) pendant l'exécution.
- `gridModel` (pur) : colonnes (largeur mesurée sur 200 lignes), lignes chargées, sélection (cellules, lignes, colonnes), copie TSV / CSV / JSON / `INSERT`, tri local ; `ResultGrid` virtualisé en lignes et colonnes (technique de l'historique Git), `NULL` grisé, nombres à droite, binaire en aperçu, cellule tronquée marquée.
- `ResultsPanel` : « Résultats n lignes · durée » (maquette), onglets par instruction d'un script, « n lignes modifiées », « Charger plus » / « Tout charger », « Historique », « Exporter » (CSV, JSON, Markdown ; « Toute la requête » pour une lecture seulement), résultat « annulée » / « en pause ».
- `HistoryPanel` : par connexion, recherche, relancer (dans la console), copier ; `ExplainView` : arbre du plan avec coûts.
- Disposition « Données » (maquette `Data.png`) ajoutée au sélecteur « Disposition ».
- Menus contextuels : cellule (Copier la valeur, Copier la ligne en JSON / `INSERT`, Ouvrir la visionneuse, Filtrer par cette valeur → `WHERE` écrit dans la console), en-tête (Trier, Copier le nom, Masquer), onglet de console (Renommer, Changer de connexion, Fermer), entrée d'historique.
- Raccourcis `sqlRun` (`Ctrl+Entrée`), `sqlRunAll` (`Ctrl+Maj+Entrée`), `sqlStop` (`Ctrl+F2`) dans `BINDINGS` (portée éditeur SQL / requête).

- [ ] **Step 1:** tests TS `gridModel::selection_copy_formats`, `gridModel::column_widths_from_sample`, `gridModel::local_sort_keeps_nulls_last`, `sqlCompletion::tables_columns_and_aliases` → échouent → code → passent.
- [ ] **Step 2:** composants, disposition, menus, raccourcis.
- [ ] **Step 3: Vérifier** : SQLite de 1 million de lignes générées dans le scratchpad (défilement, « Charger plus », annulation, export CSV), `DELETE FROM t;` → boîte de confirmation ; Postgres de test si Docker tourne (requête de la maquette, `EXPLAIN`) ; captures 1440×900 de l'éditeur et des résultats comparées à `Data.png` (clair, sombre), chaque écart corrigé.
- [ ] **Step 4:** les 4 commandes ; **Commit** `feat(db): editeur sql avec completion du schema, grille virtualisee, historique, export et plan`

### Task 7: Bases de test par Docker, `.env`, environnements, navigateur Redis — 5b

**Files:**
- Create: `crates/docker/src/provision.rs`, `crates/docker/tests/provision.rs`, `crates/core/src/environments.rs`, `src-tauri/src/environments.rs`, `ui/src/db/{CreateTestDbDialog.tsx,EnvPreview.tsx,RedisBrowser.tsx,RedisConsole.tsx}`, `ui/src/workbench/EnvironmentPicker.tsx`
- Modify: `crates/docker/src/lib.rs`, `src-tauri/src/{docker.rs,db.rs,quit.rs,lib.rs}`, `crates/core/src/events.rs`, `ui/src/db/DbExplorer.tsx` (bouton « Créer une base de test »), `ui/src/palette/*` (groupe « Environnements »), `ui/src/workbench/StatusBar.tsx`, `crates/core/src/terminal/*` et tâches de la Phase 3 (variables de l'environnement actif)

**Interfaces:**
- `provision` : `ProvisionSpec { engine: Postgres|MySql|MariaDb|Redis, version, name, persistent: bool, project_hash }` ; `plan(spec, port_in_use) -> ProvisionPlan { image, port (usuel s'il est libre, sinon éphémère), bind: 127.0.0.1, labels { dev.absinthe.managed=1, project, temporary }, volume: Option<String /* absinthe-<projet>-<nom> */>, env (identifiants) }` ; `run(engine, plan, secret) -> ProvisionedDb { container_id, host, port, user, database }` (pull par la CLI avec progression, création, attente de disponibilité par une vraie connexion, 60 s) ; `cleanup_candidates(snapshot) -> Vec<Container>` (étiquetés `temporary=1` restés après un plantage) ; suppression des temporaires à la fermeture (volumes anonymes compris).
- `.env` : `env_preview(path, var, value) -> Diff` (ajout ou remplacement), `env_apply` par le document du cœur ; `.env` non ignoré par Git (`git check-ignore`) → avertissement en tête et proposition `.env.local`.
- `environments` : `Environment { name, vars: Vec<(String, Value::{Plain, Secret})>, services: Vec<ServiceRef::{Compose{file, service}, Container{id}}>, connection: Option<String> }` dans `<données>/projects/<empreinte>/environments.toml` ; `dev` toujours présent (variables de `.env`) ; `switch(name)` démarre les services arrêtés, change l'environnement des **nouveaux** terminaux et tâches (`CoreEvent::EnvironmentChanged`), signale les terminaux ouverts.
- UI : `CreateTestDbDialog` (moteur, version, nom, Temporaire / Persistante, variable ; récapitulatif « port 54320 sur 127.0.0.1, identifiants dans le trousseau, supprimée à la fermeture ») ; progression ; connexion ajoutée (badges `TEST` / `DOCKER`), ligne « temporaire · supprimé à la fermeture » dans Docker ; `EnvPreview` ; palette « Basculer vers l'environnement <nom> » + badge (maquette `Palette.png`) ; sélecteur dans la barre d'état ; « Afficher le mot de passe » = copie par le cœur, presse-papiers effacé après 30 s ; `RedisBrowser` (arbre `SCAN` groupé par `:`, type, TTL, visionneuse) et `RedisConsole` (complétion des commandes, confirmations).
- `ConfirmClose` nomme les bases temporaires supprimées.

- [ ] **Step 1 (Review Focus 3, 8, 9) :** tests `provision::picks_free_port_when_default_taken`, `provision::binds_loopback_only`, `provision::temporary_db_has_no_named_volume`, `provision::cleanup_only_touches_managed_resources` (faux moteur avec des conteneurs non étiquetés : jamais dans les candidats), `env::preview_replaces_existing_variable`, `env::warns_when_dotenv_not_ignored`, `environments::switch_affects_new_terminals_only`, `environments::stored_outside_repo` → échouent → code → passent.
- [ ] **Step 2:** glue, dialogues, palette, barre d'état, navigateur Redis.
- [ ] **Step 3: Vérifier** (Docker Desktop démarré) : base Postgres temporaire puis Redis persistante créées depuis le bouton ; connexion ouverte, requête ; `.env` d'un projet de test du scratchpad : aperçu, accord ; bascule `test` → nouveau terminal a `DATABASE_URL` ; fermeture du projet → confirmation qui nomme la base temporaire, conteneur supprimé ; persistante et son volume supprimés à la main (confirmation) en fin de vérification ; captures comparées à `Data.png` (bas de la colonne gauche, ligne `TEST`) et `Palette.png` (groupe Environnements).
- [ ] **Step 4:** les 4 commandes ; **Commit** `feat(db): bases de test par docker, variables du projet, environnements et navigateur redis`

### Task 8: Socle — hôte du projet (`Fs`, exécution, PTY, lanceurs par projet) — 5c

**Files:**
- Create: `crates/core/src/host.rs`, `crates/core/tests/host.rs`
- Modify: `crates/core/src/{app.rs (Workspace.host),fs.rs,lib.rs,process.rs (Process déplacé depuis absinthe-lsp),document.rs (clé (hôte, chemin)),persist.rs (projets ssh://),project.rs,terminal/mod.rs (PtySpawner)}`, `crates/lsp/src/{process.rs (réexporte Process),supervisor.rs (Fs et Launcher par projet)}`, `crates/dap/src/*` (lanceur par projet), `crates/git/src/runner.rs` (`ExecGit` au-dessus d'`Exec`), `crates/search/*`, `crates/project/*`, `crates/agents/*` (Exec de l'hôte), `src-tauri/src/{state.rs (plus de Fs global),documents.rs,projects.rs,lsp.rs,lib.rs}`

**Interfaces:**
```rust
pub enum HostId { Local, Ssh(String /* profil */) }
pub struct ProjectHost { pub id: HostId, pub fs: Arc<dyn Fs>, pub exec: Arc<dyn Exec>, pub pty: Arc<dyn PtySpawner>, pub launcher: Arc<dyn Launcher> }
pub trait Exec: Send + Sync { fn spawn(&self, program: &str, args: &[String], cwd: &Path, env: &[(String, String)]) -> io::Result<Process>; }
pub trait PtySpawner: Send + Sync { fn spawn(&self, shell: &ShellSpec, cwd: &Path, env: &[(String, String)], size: (u16, u16)) -> io::Result<Box<dyn PtyHandle>>; }
pub struct ProjectUri { pub host: HostId, pub path: PathBuf }   // "D:\\x" | "ssh://vps/srv/x" ; parse / to_string sans perte
pub fn local_host(dirs) -> ProjectHost;                              // LocalFs, LocalExec (process::command), portable-pty, LocalLauncher
```
- `Workspace.host: Arc<ProjectHost>` ; tout accès qui passait par `state.fs` ou lançait un processus local prend l'hôte du projet (documents, explorateur, surveillance, LSP, DAP, Git, recherche, palette, détection, tâches, terminaux, agents). Aucun changement de comportement en local.
- Chemins d'un hôte distant : `RemotePath` utilitaires `join_posix`, `normalize` (`\` → `/`, refus d'un nom contenant `\`) ; les chemins distants ne passent jamais par `Path::join` du système.
- Projets récents et dispositions enregistrent l'URI (`ssh://…`) ; les projets distants s'affichent dans l'accueil (badge « Distant ») sans se connecter.

- [ ] **Step 1 (Review Focus 10) :** tests `host::project_uri_roundtrip` (local Windows, local macOS, `ssh://vps/srv/a b`), `host::same_path_on_two_hosts_is_two_documents`, `host::remote_paths_never_use_backslash`, `host::workspace_uses_its_host_fs` (faux `Fs` en mémoire comme hôte : ouverture, enregistrement, explorateur, recherche passent par lui) → échouent → code → passent.
- [ ] **Step 2:** migration de tous les appelants ; **toute la suite existante reste verte** sans modification de ses attentes.
- [ ] **Step 3: Vérifier** : instance isolée sur une copie d'AbsintheIDE dans le scratchpad — ouverture, édition, enregistrement, terminal, Git, recherche, rust-analyzer réel (`HANDOFF.md`) : comportement identique ; mémoire et démarrage inchangés (± 5 %).
- [ ] **Step 4:** les 4 commandes ; **Commit** `refactor(core): hote du projet (fs, execution, pty, lanceurs) a la place du fs global`

### Task 9: Crate `absinthe-remote` — configuration, connexion, authentification, clés d'hôte — 5c

**Files:**
- Create: `crates/remote/{Cargo.toml,src/lib.rs,src/config.rs,src/known_hosts.rs,src/auth.rs,src/agent.rs,src/connection.rs,src/forward.rs,src/prompt.rs}`, `crates/remote/tests/{config.rs,ssh.rs,support/server.rs,fixtures/ssh_config/*}`
- Modify: `Cargo.toml` (membre `crates/remote`), `THIRD_PARTY_LICENSES.md`

**Interfaces:**
- `config` : `SshFiles { user_config: Option<PathBuf>, home }` ; `resolve(host, files) -> HostConfig { host_name, user, port, identity_files, identities_only, identity_agent, proxy_jump: Vec<HostConfig>, proxy_command, server_alive, connect_timeout, known_hosts_files, strict: Ask|Yes }` (directives de la conception §4.2 ; `Include` avec globs ; `%h %u %r ~` ; `no` / `accept-new` → `Ask`) ; `hosts(files) -> Vec<HostEntry>` (hôtes nommés sans joker) ; directives inconnues renvoyées pour « Sortie › SSH ».
- `known_hosts` : lecture (noms hachés `|1|`, `[hôte]:port`, marqueurs `@revoked` → refus) ; `check(host, port, key) -> Known | Unknown { fingerprint_sha256, key_type } | Changed { expected }` ; `append(file, host, port, key)` (après confirmation seulement).
- `prompt::Prompter` : `Prompt::{HostKey { host, fingerprint, key_type }, Passphrase { key }, Password { user, host }, KeyboardInteractive { name, instructions, prompts }}` → `Answer` ; `remember: bool` (décoché par défaut).
- `auth` : agent → clés → clavier interactif → mot de passe ; `agent` : Windows `\\.\pipe\openssh-ssh-agent`, Pageant, `SSH_AUTH_SOCK` / `IdentityAgent` ; `.ppk` direct si le crate le permet, sinon message.
- `connection` : `Connection::open(cfg, prompter, secrets: &dyn SecretStore) -> Arc<Connection>` ; `ProxyJump` (canal `direct-tcpip` de l'hôte précédent comme transport) ; `ProxyCommand` (processus local, stdio = transport) ; `state() -> watch<ConnState::{Connecting, NeedsInput, Connected { latency }, Reconnecting { attempt, next_in }, Failed { reason }}>` ; maintien de vie 15 s, coupure après 3 échecs, reconnexion 1, 2, 4… 30 s avec les mêmes moyens d'authentification ; `on_reconnect` (abonnés : SFTP, LSP, tunnels, surveillance) ; comptage des utilisateurs, fermeture 5 min après le dernier.
- `forward` : `forward_local(to) -> LocalForward { port }` (écoute `127.0.0.1:0`, un canal `direct-tcpip` par connexion entrante) ; `stream_local(path) -> ChannelStream` (`direct-streamlocal@openssh.com`).
- Serveur de test (`tests/support/server.rs`, `russh` serveur) : clé d'hôte choisie, mot de passe, clé publique, clavier interactif, SFTP sur un dossier temporaire (`russh-sftp` serveur), `exec` de commandes locales du test, PTY simulé, `direct-tcpip`, coupure à la demande.

- [ ] **Step 0 (revérification) :** `russh` (agent par pipe nommé Windows, Pageant, `direct-streamlocal`, clés `.ppk`, fournisseur crypto), `russh-sftp` (serveur pour les tests, `posix-rename`).
- [ ] **Step 1:** tests `config::include_globs_and_wildcards`, `config::first_match_wins_like_openssh`, `config::tokens_expanded`, `config::proxy_jump_chain`, `known_hosts::hashed_and_bracketed_entries`, `known_hosts::revoked_is_refused` → échouent → code → passent.
- [ ] **Step 2 (Review Focus 4, 7) :** avec le serveur de test : `ssh::unknown_host_requires_confirmation` (refus → pas de connexion, rien écrit ; accord → ligne ajoutée au `known_hosts` temporaire), `ssh::changed_host_key_is_refused` (aucune réponse du `Prompter` ne peut l'accepter), `ssh::proxy_jump_checks_each_hop`, `ssh::agent_auth` (agent de test sur un pipe nommé / socket du scratchpad), `ssh::key_with_passphrase_from_prompt`, `ssh::password_not_remembered_by_default`, `ssh::keyboard_interactive`, `ssh::reconnects_after_drop` (état `Reconnecting` puis `Connected`, abonnés rappelés), `forward::local_forward_binds_loopback` → passent.
- [ ] **Step 3:** les 4 commandes ; **Commit** `feat(remote): connexion ssh, configuration openssh, agents, cles d'hote strictes et reconnexion`

### Task 10: Hôte distant — `RemoteFs`, exécution, PTY, lanceurs, Git, surveillance, recherche — 5c

**Files:**
- Create: `crates/remote/src/{fs.rs,exec.rs,pty.rs,launcher.rs,watch.rs,search.rs,files.rs,uri.rs,host.rs}`, `crates/remote/tests/{fs_contract.rs,exec.rs,watch.rs,search.rs}`, `crates/core/tests/fs_contract/mod.rs` (suite de contrat partagée)
- Modify: `crates/core/tests/*` (`LocalFs` passe par la même suite), `crates/lsp/src/supervisor.rs` (traduction d'URI par hôte), `crates/search/src/lib.rs` (format commun des résultats distants), `crates/project/src/complete/*` (chemins par l'hôte)

**Interfaces:**
- `fs::RemoteFs: Fs` : SFTP ; `write_atomic` (temporaire voisin + `posix-rename@openssh.com`, sinon sauvegarde / renommage / suppression ; droits conservés) ; `rename` refuse d'écraser ; `remove_to_trash` (corbeille XDG si présente, sinon `Err(NoTrash)` → l'appelant confirme une suppression définitive) ; requêtes parallèles (64 en vol) ; `stat_base(path) -> Base { mtime, size, hash }` et `write_if_unchanged(path, data, base) -> Result<(), Conflict { remote }>`.
- `exec::SshExec: Exec` (canal `exec`, environnement par `env` puis préfixe `env K=V` si le serveur refuse `AcceptEnv`, `cd` échappé) ; `pty::SshPty: PtySpawner` (canal PTY, redimensionnement, scripts d'intégration du shell écrits dans `~/.cache/absinthe/shell/` en 0700) ; `launcher::SshLauncher: Launcher` (serveur du `PATH` distant ; absent → `Missing` avec la commande d'installation de `languages.toml`) ; `GitRunner` distant = `ExecGit` de la Task 8 sur `SshExec`.
- `uri` : `to_server(ssh://vps/srv/x/a.rs) -> file:///srv/x/a.rs` et retour ; appliqué par le superviseur LSP pour un projet distant.
- `watch` : `inotifywait -m -r -e modify,create,delete,move --format '%e|%w%f'` si présent, sinon `fswatch`, sinon scrutation 5 s des dossiers dépliés et documents ouverts ; sortie vers le `Debouncer` de la Phase 1.
- `search` / `files` : `rg --json` sinon `git grep -n -z` sinon `grep -rnIZ` ; liste `rg --files` sinon `git ls-files -co --exclude-standard -z` sinon `find -print0` (exclusions habituelles) ; résultats au format d'`absinthe-search`, documents modifiés du cœur substitués.
- `host::ssh_host(conn) -> ProjectHost`.

- [ ] **Step 1 (Review Focus 11, 12) :** suite de contrat `fs_contract` (lecture, écriture atomique, fichier temporaire jamais laissé, renommage sans écrasement, création refusée si existe, dossier, liens, droits) passée par `LocalFs` **et** `RemoteFs` (serveur de test) → `remote::fs_contract` ; `remote::uri_translation_roundtrip` (espaces, `%`, Unicode) ; `remote::changed_remote_file_needs_confirmation` (`write_if_unchanged` → `Conflict`) → échouent → code → passent.
- [ ] **Step 2:** `exec::env_cwd_and_exit_code`, `exec::backslash_never_reaches_remote`, `watch::inotify_events_debounced` et `watch::polling_fallback_only_open_dirs` (faux `Exec`), `search::rg_json_parsed`, `search::grep_fallback_parsed`, `files::fallback_order` → passent.
- [ ] **Step 3:** test d'intégration `#[ignore]` (`ABSINTHE_TEST_DOCKER=1`) sur le conteneur `crates/remote/tests/sshd/Dockerfile` (Debian slim, `openssh-server`, bash, git, `inotify-tools`, ripgrep ; clé de test générée, `127.0.0.1`) : contrat `Fs`, `exec`, PTY bash, `inotifywait`, `rg`, `git status` par le `GitRunner` distant.
- [ ] **Step 4:** les 4 commandes ; **Commit** `feat(remote): fichiers par sftp, execution, terminaux, lanceurs, git, surveillance et recherche a distance`

### Task 11: Développement distant dans l'IDE — hôtes, projet distant, hors ligne, processus, ports — 5c

**Files:**
- Create: `src-tauri/src/remote.rs`, `ui/src/remote/{remoteStore.ts,remoteStore.test.ts,HostsPanel.tsx,HostRow.tsx,RemoteFolderPicker.tsx,PromptCard.tsx,ProcessesPanel.tsx,PortsPanel.tsx,RemoteStatus.tsx,ProfileDialog.tsx}`, `crates/remote/src/{processes.rs,ports.rs}`, `crates/remote/tests/processes.rs`
- Modify: `crates/core/src/{events.rs,registry.rs (panneaux remoteHosts, remoteProcesses, ports),document.rs (état hors ligne, base)}`, `src-tauri/src/{lib.rs,state.rs,projects.rs,documents.rs,quit.rs,secrets.rs}`, `crates/project/src/complete/sources.rs` (source `SshHosts`), `ui/src/welcome/*` (« Se connecter en SSH », projets distants), `ui/src/workbench/{ActivityBar.tsx,StatusBar.tsx,TitleRow.tsx,keymap.ts}`, `ui/src/editor/*` (pastille hors ligne), `ui/src/palette/*`, `ui/src/lib/core.ts`

**Interfaces:**
- `RemoteManager` : connexions par hôte (Task 9), `remote_open(uri)` → connexion (cartes `SshPrompt`), hôte distant (Task 10), `Workspace` ouvert comme un projet local ; reconnexion : SFTP, LSP (`didOpen` du texte du cœur), surveillance (rechargement des dossiers ouverts), tunnels ; terminaux distants morts → « Connexion perdue » + « Rouvrir » (dernier dossier connu).
- Documents distants : `DocOffline { doc, offline }` ; `Ctrl+S` hors ligne → enregistrement différé ; à la reconnexion `write_if_unchanged` → conflit → boîte avec diff (Garder le mien / Prendre le distant / Comparer) ; fermeture de l'IDE : `ConfirmClose` nomme les documents hors ligne, texte gardé dans `<données>/remote/unsaved/<empreinte>` et proposé à la réouverture.
- `processes` : `list(exec) -> Vec<Proc { pid, ppid, user, cpu, rss, elapsed, args, started_by_ide }>` (`ps -eo …`, Linux et macOS) ; `signal(pid, Term|Kill)` après confirmation nommant le processus.
- `ports` : détection `http://localhost:NNNN` dans la sortie d'une tâche ou d'un terminal distant (détecteur de la Phase 3) → `forward_local` sur le même port local s'il est libre (sinon suivant) + notification ; liste, ajout, fermeture, ouvrir dans le navigateur.
- UI : panneau « HÔTES » (`~/.ssh/config`, profils, récents ; point d'état, latence ; Se connecter, Ouvrir un dossier distant…, Nouveau terminal, Processus, Ports, Modifier le profil, Copier la commande `ssh`) ; `PromptCard` (empreinte, phrase secrète, mot de passe, 2FA ; « Mémoriser dans le trousseau » décoché ; aucun raccourci n'accepte une empreinte) ; barre de titre `vps:/srv/x` ; barre d'état « ssh · vps · 24 ms » / « reconnexion dans 4 s » ; accueil « Se connecter en SSH » et projets récents « Distant » (maquette `Welcome.png`) ; raccourci `remotePanel` (`Ctrl+Maj+H`) ; palette « Se connecter à <hôte> », « Ouvrir un dossier distant sur <hôte> » ; menus contextuels sur hôtes, processus, ports.

- [ ] **Step 1 (Review Focus 1, 12) :** tests `remote::disconnect_keeps_dirty_doc` (serveur de test coupé pendant l'édition : document intact et « hors ligne », `Ctrl+S` différé, reconnexion → enregistré ; fichier changé à distance entre-temps → conflit, rien écrasé), `remote::unsaved_offline_docs_survive_quit`, `remote::lsp_reopens_documents_after_reconnect` (faux serveur de langage par `exec` : `didOpen` reçu deux fois avec le texte du cœur), `processes::ps_output_parsed_linux_and_macos`, `ports::detected_url_creates_loopback_forward`, TS `remoteStore::status_text_and_offline_tabs` → échouent → code → passent.
- [ ] **Step 2:** glue, panneaux, cartes, accueil, barre d'état, palette, source `SshHosts` de la complétion du terminal.
- [ ] **Step 3: Vérifier** (Docker Desktop démarré, conteneur `sshd` de test, relais de latence 50 ms) : ouvrir `ssh://test/home/dev/projet` (copie d'un petit projet Rust et TypeScript), empreinte confirmée, arborescence, édition, enregistrement, recherche, Git, terminal bash avec suggestions, `rust-analyzer` / `typescript-language-server` installés dans l'image → diagnostics à distance ; `docker pause` du conteneur → hors ligne, reprise ; processus listés, arrêt confirmé ; `python3 -m http.server 8000` dans le terminal distant → port redirigé et ouvert ; captures (panneau Hôtes, barre d'état, accueil comparé à `Welcome.png`) clair et sombre, soumises à l'auteur pour le panneau sans maquette.
- [ ] **Step 4:** les 4 commandes ; **Commit** `feat(remote): projets distants, documents hors ligne sans perte, processus et ports rediriges`

### Task 12: Distant pour les autres domaines — tunnels BDD, Docker distant, agents distants — 5c

**Files:**
- Create: `crates/remote/tests/tunnels.rs`, `crates/agents/tests/remote.rs`
- Modify: `src-tauri/src/{db.rs (tunnel par profil SSH),docker.rs (moteur d'un projet distant ou contexte ssh://),agents.rs}`, `crates/docker/src/engine.rs` (transport par canal SSH), `crates/agents/src/{workspace/git.rs,manager.rs}` (copie de session et propositions par l'hôte du projet), `ui/src/db/ConnectionDialog.tsx` (choix du profil SSH), `ui/src/docker/DockerPanel.tsx` (hôte affiché), `ui/src/agents/NewSessionDialog.tsx` (projet distant hors Git → explication)

**Interfaces:**
- Tunnel BDD : profil avec `ssh` → `forward_local((host, port))` sur la connexion de l'hôte, pilote connecté à `127.0.0.1:<port local>` ; tunnel fermé avec la connexion BDD, rouvert à la reconnexion SSH (connexion BDD rétablie, requête en cours marquée « interrompue »).
- Docker distant : `stream_local("/var/run/docker.sock")` → `bollard` par transport personnalisé si disponible (Task 1 Step 0), sinon relais par pipe nommé Windows à ACL de l'utilisateur / socket Unix dans un dossier 0700 ; **jamais un port TCP** ; Compose distant par `SshExec` ; bases de test distantes : ports publiés sur le `127.0.0.1` distant, atteints par tunnel.
- Agents distants : détection et lancement par l'`Exec` de l'hôte ; copie de session = worktree distant `~/.absinthe/worktrees/<empreinte>/<nom>` par le `GitRunner` distant ; propositions lues par `RemoteFs` ; projet distant hors Git → session refusée avec explication ; installation de l'agent distant : commande de `agents.toml`, confirmée, terminal distant visible.

- [ ] **Step 1:** tests `tunnels::db_over_ssh_forward` (serveur de test + SQLite servi par un petit serveur TCP de test ; port local sur `127.0.0.1` seulement), `tunnels::reopened_after_reconnect`, `docker::remote_socket_never_on_tcp`, `agents::remote_session_copy_is_remote_worktree` (faux agent ACP lancé par `exec` sur le serveur de test), `agents::remote_non_git_project_refused` → échouent → code → passent.
- [ ] **Step 2: Vérifier** (conteneurs de test : `sshd` + `postgres:17-alpine` sur le même réseau Docker, sans port publié pour Postgres) : connexion « SSH · LECTURE » par tunnel (badge de la maquette), requête, écriture refusée ; panneau Docker sur l'hôte `sshd` de test s'il expose un moteur (sinon test `#[ignore]` documenté) ; faux agent ACP installé dans l'image → session distante, proposition acceptée dans le document distant.
- [ ] **Step 3:** les 4 commandes ; **Commit** `feat(remote): tunnels des bases de donnees, docker et agents sur la machine distante`

### Task 12b: Accueil conforme à `Welcome.png` — détection, projets récents, thème, cloner — 5c

Ajoutée le 2026-12-06 à la demande de l'auteur : l'accueil est resté celui de la Phase 1 (`ui/src/workbench/Home.tsx`) ; la maquette jet-01 `Welcome.png` (clair et sombre) est appliquée en entier ici, après SSH (Task 11).

**Files:**
- Create: `crates/git/src/clone.rs` (+ tests `crates/git/tests/clone.rs`), `ui/src/workbench/home/*` si `Home.tsx` dépasse une taille lisible
- Modify: `ui/src/workbench/Home.tsx`, `crates/core/src/persist.rs` (projets récents : stack détectée et nombre de fenêtres ouvertes), `src-tauri/src/{projects.rs,git.rs}`, `ui/src/lib/core.ts`

**Contenu (maquette `docs/design/jet-01/screens/Welcome.html`, valeurs exactes) :**
- Colonne gauche : « Ouvrir un dossier » (avec son raccourci actuel), « Cloner un dépôt », « Se connecter en SSH » (Task 11), « Nouveau projet depuis un modèle » **seulement si l'auteur a choisi les modèles** (sinon absent, pas grisé) ; choix du thème Sombre / Clair / Système (`SegmentedControl`, même réglage que « Réglages ») ; signature « by Seoloon » (jamais « coresys »).
- Projets récents : sigle, nom, chemin (ou `ssh://hôte · chemin`), badges de stack (`Rust · Tauri`, `Next.js`, `Distant`), « N fenêtres » quand le projet est ouvert, sinon date relative (« ce matin », « hier », « lun. »).
- Carte « Ce que j'ai détecté dans <projet> » pour le projet sélectionné : stack, scripts, services (« Docker non démarré »), temps d'analyse, propositions à cocher (détection de la Phase 3, `DetectedProject`), « Rien n'est modifié dans le projet sans votre accord », « Cette fenêtre / Nouvelle fenêtre », « Ouvrir le projet » qui applique seulement les propositions cochées. Projet distant : détection par l'hôte du projet, sans connexion tant qu'il n'est pas ouvert (carte réduite au chemin).
- « Cloner un dépôt » : URL + dossier parent, `git clone` par `RepoQueue` (progression, annulation, identifiants par le gestionnaire de Git, jamais par l'IDE), puis ouverture avec la carte de détection.

- [ ] **Step 1:** tests `clone::clones_local_bare_repo`, `clone::cancel_removes_partial_folder`, `clone::existing_non_empty_target_refused`, projets récents `recent_keeps_stack_and_last_open` → échouent → code → passent.
- [ ] **Step 2:** interface, puis **Vérifier** : captures 1440×900 clair et sombre comparées à `Welcome.png` / `Welcome.light.png`, chaque écart corrigé ; clonage d'un dépôt nu local de test ; projet distant de la Task 11 affiché « Distant » sans connexion.
- [ ] **Step 3:** les 4 commandes ; **Commit** `feat(accueil): accueil du jet-01 — detection, projets recents, theme, cloner un depot`

### Task 13: Mesures et point de passage — 5d

- [ ] Mesures conception §9 sous Windows : démarrage, événement Docker → liste (100 conteneurs du faux moteur), journaux 10 000 lignes/s, premier lot → affiché, grille 100 000 × 30, 10 M de lignes (mémoire, annulation), schéma de 5 000 tables (SQLite généré), fichier distant 100 Kio et dossier de 1 000 entrées sur lien simulé de 50 ms, écho du terminal distant, reconnexion, mémoire par connexion SSH, taille de l'installateur ; `docs/perf/phase5-windows.md` et gabarit macOS ; ADR 0006 complété si un budget change.
- [ ] `docs/checklists/phase5.md` (auteur) : Docker Desktop / OrbStack / Colima sur Mac ; Pageant et agent OpenSSH de Windows réels, Trousseau macOS ; un vrai serveur (« vps ») : projet distant, rust-analyzer distant, coupure Wi-Fi réelle, tunnel vers une vraie base en lecture seule ; captures finales comparées à `Data.png`, `Welcome.png`, `Palette.png` (clair, sombre) ; panneau SSH sans maquette à valider.
- [ ] Mise à jour de `HANDOFF.md` et du statut dans `README.md`.
- [ ] **Commit** `docs(phase5): mesures et liste de verification`
