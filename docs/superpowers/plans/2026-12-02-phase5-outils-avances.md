# Phase 5 — Docker, bases de données, SSH et développement distant : plan d'implémentation

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.
>
> **Statut : provisoire, sans séance de conception.** Avant exécution : courte conception validée par l'auteur, puis détail des étapes. Décisions *(choix de l'assistant)* à confirmer.

**Goal:** Gérer Docker et Docker Compose, explorer et interroger PostgreSQL/MySQL/MariaDB/SQLite/Redis, provisionner des bases de test via Docker, et travailler sur une machine distante en SSH presque comme en local (fichiers, terminal, language servers).

**Architecture:** *(choix de l'assistant)*
- **Docker** : API du moteur Docker via `bollard`. Elle fonctionne avec Docker Desktop, OrbStack et Colima sur macOS (socket Unix) et le pipe nommé sous Windows. Compose passe par la CLI `docker compose` : l'API ne couvre pas Compose.
- **Bases de données** : `sqlx` (Postgres, MySQL/MariaDB, SQLite) et `redis`. Un trait `DbDriver` permet d'ajouter d'autres moteurs (cahier §8).
- **Distant** : `russh` + `russh-sftp` (Rust pur, async). Un `RemoteFs` implémente le trait `Fs` de la Phase 1, donc l'arborescence, les documents et la recherche marchent à distance sans réécriture. Les language servers et les terminaux distants passent par des canaux SSH `exec`/`pty`. Les chemins sont traduits entre le local et le distant (`file://` côté serveur).
- **Secrets** : `keyring` (Trousseau macOS, Gestionnaire d'identification Windows) pour les mots de passe de BDD, les phrases secrètes de clés et les jetons. Les fichiers de configuration ne contiennent que des références.

**Tech Stack:** `bollard`, `sqlx`, `redis`, `russh`, `russh-sftp`, `ssh-key`, `keyring`, `@codemirror/lang-sql`, grille de résultats virtualisée.

**Spec:** cahier §8, §9.

## Global Constraints

- Aucun secret en clair : ni en configuration, ni en journal, ni dans l'historique de requêtes. Le test `secrets::never_written_to_disk` analyse les fichiers produits pendant la suite de tests.
- Clés d'hôte SSH : vérification `known_hosts` obligatoire ; clé inconnue → empreinte affichée et confirmation ; clé changée → refus avec avertissement.
- Requêtes SQL qui modifient des données (`UPDATE`/`DELETE` sans `WHERE`, `DROP`, `TRUNCATE`) sur une connexion marquée « production » → confirmation *(choix de l'assistant : marquage par connexion)*.
- Aucun conteneur, volume ou réseau n'est supprimé sans confirmation qui le nomme. Le `.env` du projet n'est modifié qu'après aperçu et accord.
- Docker absent ou arrêté → état clair et lien d'installation/démarrage, pas d'erreur brute.

## Review Focus

1. **Connexion SSH coupée pendant l'édition d'un fichier distant** → document conservé en mémoire, marqué « hors ligne », enregistrement possible à la reconnexion ; rien n'est perdu. → test `remote::disconnect_keeps_dirty_doc` (Task 5).
2. **Résultat de requête énorme** (millions de lignes) → lecture en flux continu, limite affichée par défaut (ex. 1 000 lignes, « charger plus »), annulation. → test `db::large_result_is_streamed_and_cancellable` (Task 3).
3. **Port déjà occupé au provisionnement d'une base** → l'IDE choisit un port libre et l'indique. → test `provision::picks_free_port_when_default_taken` (Task 2).
4. **Windows : agent SSH OpenSSH (pipe nommé) ou Pageant** ; **macOS : agent du Trousseau** → les deux fonctionnent. → tests d'intégration sur la CI macOS et Windows (Task 4).
5. **Démon Docker qui redémarre pendant la diffusion des journaux** → reconnexion automatique, pas de panneau figé. → test `docker::log_stream_reconnects` (Task 1).

---

### Task 1: Docker (crate `absinthe-docker`)
- [ ] Détection (socket/pipe, contexte `docker context`), conteneurs (liste, démarrer/arrêter/redémarrer/supprimer, journaux en direct, terminal `exec` dans un panneau), images, volumes, réseaux.
- [ ] Compose : détection des fichiers `compose*.yml` du projet, `up`/`down`/`restart` par service, journaux agrégés.
- [ ] Source d'autocomplétion du terminal (point d'extension de la Phase 3, Task 7) : conteneurs, images, volumes, réseaux et services Compose proposés après `docker …` / `docker compose …`.
- [ ] Tests : clients simulés pour la logique ; tests d'intégration sur la CI uniquement là où Docker est disponible. `docker::log_stream_reconnects`.

### Task 2: Provisionnement de bases de test
**Interfaces :** `provision(spec: DbProvisionSpec { engine: Postgres|MySql|MariaDb|Redis, version, persistent: bool, name }) -> ProvisionedDb { container_id, host, port, user, secret_ref, url }`.
- [ ] Image officielle, port libre, identifiants générés stockés via `keyring`, volume nommé si persistant (sinon `--rm`) ; proposition d'écrire `DATABASE_URL` dans `.env` (aperçu + accord) ; connexion ajoutée automatiquement à l'explorateur.
- [ ] Tests : `provision::picks_free_port_when_default_taken`, `provision::temporary_db_has_no_volume`.

### Task 3: Bases de données (crate `absinthe-db`)
**Interfaces :** `trait DbDriver { connect, schemas, tables, columns, indexes, execute(sql, cancel) -> Stream<Row batch>, explain }` ; implémentations Postgres, MySQL/MariaDB, SQLite (`sqlx`), Redis (explorateur de clés + console de commandes).
- [ ] Gestion des connexions (profils, SSL, tunnel SSH via la Task 4), identifiants via `keyring`.
- [ ] Interface : explorateur (schémas, tables, colonnes), vue du schéma, éditeur SQL (`@codemirror/lang-sql` avec complétion depuis le schéma), exécution de la sélection ou de l'instruction sous le curseur, grille de résultats virtualisée, export CSV/JSON, historique par connexion (SQLite local, sans secrets).
- [ ] Tests : SQLite en mémoire pour la logique commune ; `db::large_result_is_streamed_and_cancellable`, `db::history_excludes_secrets`.

### Task 4: SSH (crate `absinthe-remote`)
- [ ] Profils SSH (import de `~/.ssh/config`, Include et Host joker), authentification par agent (OpenSSH/Pageant sous Windows, agent système sous macOS), par clé (phrase secrète via `keyring`), par mot de passe (non mémorisé par défaut), `known_hosts`, ProxyJump.
- [ ] Tests : serveur SSH de test (`russh` serveur dans le test) : `ssh::unknown_host_requires_confirmation`, `ssh::changed_host_key_is_refused`, `ssh::agent_auth`.

### Task 5: Développement distant
- [ ] Ouvrir un projet distant (`ssh://hôte/chemin`) : `RemoteFs` (SFTP) pour l'arborescence, les documents et la surveillance (scrutation périodique, ou `inotifywait` distant s'il existe), terminaux distants, exécution de commandes et tâches, liste et arrêt de processus distants.
- [ ] Language servers distants : lancés sur la machine distante via `exec` (le multiplexeur de Phase 2 est réutilisé tel quel, seul le transport change), traduction des URI.
- [ ] *(choix de l'assistant)* « Environnements distants » = SSH + conteneurs Docker (`docker exec` comme second transport du même trait), sans support complet des devcontainers dans cette phase.
- [ ] Tests : `remote::disconnect_keeps_dirty_doc`, `remote::uri_translation_roundtrip`, `remote::fs_contract` (la même suite de contrat que `LocalFs`).

### Task 6: Mesures et point de passage
- [ ] Latence d'ouverture et d'enregistrement d'un fichier distant, réactivité de la complétion à distance ; `docs/checklists/phase5.md`.
