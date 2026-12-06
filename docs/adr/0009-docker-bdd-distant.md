# 0009 — Docker par l'API du moteur, bases de données en pilotes natifs, SSH sans programme distant

- **Statut :** proposé (assistant, 2026-12-06) — à valider par l'auteur.
- **Contexte :** cahier §8, §9 ; ADR 0002 (ressources détenues par le cœur) ; conception
  `docs/superpowers/specs/2026-12-04-phase5-outils-avances-design.md`.
- **Décision :**
  1. **Docker hybride.** L'API du moteur par `bollard` 0.22 (pipe nommé, socket Unix, `tcp://`) pour l'état, les
     événements, les journaux, les statistiques, le pilotage et `exec` ; la commande `docker` de l'utilisateur pour
     Compose, `pull`, `login` (sa configuration, ses identifiants). `ssh://` : refusé par ce crate
     (`NeedsSshConnection`), servi plus tard par la connexion SSH de l'IDE.
  2. **Bases de données** : pilotes natifs en protocole texte (`tokio-postgres`, `mysql_async`, `rusqlite` compilé,
     `redis`), TLS `rustls` ; le serveur formate toute valeur comme `psql` / `mysql`.
  3. **SSH** : `russh` + `russh-sftp`, aucun programme installé sur la machine distante.
  4. **Hôte de projet** (`ProjectHost`) par `Workspace` : documents, Git, LSP, terminaux passent par lui.
- **Vérifications faites (Step 0, 2026-12-06) :**
  - `bollard` 0.22.0 : `Docker::connect_with_host` accepte `npipe://` (Windows), `unix://`, `tcp://` ; la fonction
    `connect_with_custom_transport` existe (Task 12, Docker par SSH) ; **`since` des journaux est en secondes entières
    (`i32`)** : une reprise rejoue la seconde de la dernière ligne, le suivi supprime les doublons par (horodatage,
    texte) ; `events()` renvoie un flux qui se termine avec la connexion.
  - Docker Desktop est installé et son moteur arrêté sur la machine de l'auteur : les tests passent par un faux moteur
    HTTP (`crates/docker/tests/support`) ; un test réel ne se lance que par `ABSINTHE_TEST_DOCKER=1`.
- **Conséquences :** un faux moteur à maintenir à côté des tests ; la CLI `docker` reste nécessaire pour Compose
  (état `CliMissing` sinon : Compose et `pull` désactivés avec explication).
