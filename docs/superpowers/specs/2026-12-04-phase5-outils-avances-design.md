# AbsintheIDE — Conception Phase 5 (Docker, bases de données, SSH et développement distant)

Date : 2026-12-04 · Références : `CAHIER_DES_CHARGES.md` §3.3, §8, §9, §11, §12, §15 · ADR 0002, 0005, 0006, 0007 ·
conceptions Phase 2 (trait `Launcher`, modules livrés), Phase 3 (`absinthe_core::process`, `GitRunner`, détection du
projet, `CompletionSource`, intégration du shell, palette « Environnements » reportée ici), Phase 4 (`keyring`,
`src-tauri/src/secrets.rs`, confirmation par empreinte, agents dans des copies de session) · maquettes
`docs/design/jet-01/screens/Data.png` (+ `.light`), `Welcome.png` (« Se connecter en SSH », projet récent
`ssh://vps · /srv/dokploy` « Distant », « Docker non démarré », « Démarrer le conteneur Postgres »), `Palette.png`
(groupe « Environnements » : « Basculer vers l'environnement test » · `postgres-test · Docker`), barre d'activité de
toutes les maquettes (icônes « Bases de données », « Docker », « SSH et distant »).

> **Statut : rédigée par l'assistant pendant l'absence de l'auteur, à valider par l'auteur — les décisions marquées
> « choix de l'assistant » peuvent être changées.** Les autres découlent du cahier, des ADR, des règles de l'auteur ou
> d'une vérification faite sur cette machine le 2026-12-04 : Docker Desktop installé pour l'utilisateur
> (`%LOCALAPPDATA%\Programs\DockerDesktop`, CLI 29.7.2), **moteur arrêté** (pipe `dockerDesktopLinuxEngine` absent),
> contextes `default` (`npipe:////./pipe/docker_engine`) et `desktop-linux` (courant) ; client OpenSSH de Windows 9.5p2
> (`System32\OpenSSH`), OpenSSH 9.7p1 de Git pour Windows (binaire `sshd` compris) ; service `ssh-agent` arrêté, pas de
> service `sshd` ; WSL présent ; ni `psql`, ni `mysql`, ni `sqlite3`, ni `redis-cli`. Les clés et `known_hosts` de
> l'auteur (`~/.ssh`) ne sont **jamais** utilisés par les tests.
>
> **À revérifier en début de tâche** (Step 0, comme la Phase 4) : versions et fonctions des crates `bollard`
> (transport personnalisé), `russh` / `russh-sftp` (agent par pipe nommé et Pageant, `direct-streamlocal`, clés PuTTY),
> `tokio-postgres` (`simple_query_raw` en flux), `mysql_async` (`query_iter` en flux), `sqlparser` (positions dans le
> texte). Tout écart corrige cette conception avant le code.

## 1. Objectifs, non-objectifs, anti-objectifs

**Objectifs** (cahier §8, §9) : détecter Docker et gérer conteneurs, images, volumes, réseaux, journaux en direct,
Docker Compose, démarrage et arrêt des environnements de développement ; explorer et interroger PostgreSQL,
MySQL/MariaDB, SQLite et Redis (explorateur, structure des tables, éditeur SQL avec complétion du schéma, exécution,
résultats, connexions et identifiants, historique), localement, à distance et par tunnel SSH ; créer en un clic des
bases de test temporaires ou persistantes par Docker (ports, identifiants, volumes, variables d'environnement) ;
**environnements** de la palette ; profils SSH, authentification par agent, clé ou mot de passe, ouvrir un projet
distant (fichiers, édition, terminal, commandes, tâches, Git, recherche, processus, language servers sur la machine
distante, agents de la Phase 4) « aussi proche que possible du local » ; Docker comme source d'autocomplétion du
terminal (demande de l'auteur, 2026-12-02).

**Non-objectifs** *(choix de l'assistant)* : ouvrir un projet **dans** un conteneur (devcontainers, `docker exec` comme
hôte de projet : le trait d'hôte le permet plus tard ; en Phase 5 un conteneur offre terminal, journaux et inspection) ;
Kubernetes, Swarm, construction d'images assistée (un `docker build` reste une tâche) ; édition des cellules dans la
grille de résultats (lecture seule : les modifications passent par du SQL écrit et confirmé) ; diagramme
entité-relation graphique (la structure se lit en liste, clés étrangères cliquables) ; moteurs autres que les quatre
du cahier (le trait `DbDriver` les accueillera, par plugin en Phase 6) ; SQLite sur une machine distante ; hôtes
distants Windows (cibles : Linux x86_64/aarch64 et macOS) ; programme « serveur » installé sur la machine distante
(§4.1) ; redirection de l'agent SSH (`ForwardAgent`) ; X11 ; clés FIDO (`sk-*`), GSSAPI/Kerberos, `Match exec` ;
Linux comme poste client.

**Anti-objectifs** (échec même si « ça marche ») : un mot de passe, une phrase secrète, un jeton ou une URL de
connexion avec son mot de passe écrit en clair dans un réglage, un journal, l'historique des requêtes ou une trace ;
une empreinte d'hôte SSH inconnue acceptée sans confirmation, ou une empreinte **changée** acceptée tout court ; un
`DROP`, `TRUNCATE`, `DELETE`/`UPDATE` sans `WHERE` exécuté sans confirmation qui montre l'instruction ; une écriture
sur une connexion « lecture seule » ; un conteneur, volume, réseau ou image supprimé sans confirmation qui le nomme ; un
conteneur ou volume **que l'IDE n'a pas créé** touché par un nettoyage automatique ; un fichier distant écrasé alors
qu'il a changé sur le serveur depuis son ouverture, sans confirmation ; un document perdu parce que la connexion SSH
est tombée ; une requête qui gèle l'interface ou qu'on ne peut pas arrêter ; un résultat qui charge des millions de
lignes en mémoire ; un port de base de test ou de tunnel ouvert sur autre chose que `127.0.0.1` ; une installation
système (Docker, OpenSSH, un client de base) sans commande affichée et confirmée ; un accès réseau ou une connexion
(Docker, BDD, SSH) au démarrage de l'IDE ; un élément de maquette sans fonction réelle (cahier §15) ; un raccourci qui
demande AltGr sur AZERTY ; « CoreSys » dans l'interface (la maquette `Welcome.png` porte « by coresys » : retiré,
Phase 7).

## 2. Docker (crate `absinthe-docker`)

### 2.1 API du moteur ou commande `docker`

| | **API du moteur par `bollard`** (retenue pour lire et piloter) | Commande `docker` |
|---|---|---|
| Liste, inspection, démarrer / arrêter / supprimer | une requête HTTP sur le pipe / socket, JSON typé | un processus par appel (~30–60 ms sous Windows), sortie à analyser |
| Journaux en direct, statistiques, **événements** | flux HTTP (`/events` : la liste se met à jour sans scruter) | processus longs, une ligne de texte par événement |
| Terminal `exec` | flux attaché avec TTY, redimensionnable | `docker exec -it` dans un PTY : marche aussi |
| Contextes, `DOCKER_HOST` | à résoudre soi-même | natif |
| `pull` avec identifiants, Compose, `build`, `login` | identifiants des *credential helpers* à réimplémenter ; Compose absent de l'API | natif |

**Décision *(choix de l'assistant)* : hybride.** L'API (`bollard`, Rust pur, pipe nommé Windows et socket Unix) pour tout
ce qui lit l'état et le pilotage simple (conteneurs, images, volumes, réseaux, journaux, statistiques, événements,
`exec`) ; **la commande `docker` de l'utilisateur** pour ce qui dépend de sa configuration : `docker compose …`,
`docker pull` (identifiants, miroirs), `docker login`, résolution du contexte. Comme pour Git en Phase 3, l'outil de
l'utilisateur garde sa configuration ; l'API évite un processus par rafraîchissement.

### 2.2 Détection et états

- **Point d'accès** : `DOCKER_HOST` s'il est défini, sinon `docker context inspect --format '{{json .Endpoints.docker}}'`
  (un seul appel, quand le panneau Docker s'ouvre ou qu'un projet déclare des services Compose ; jamais au démarrage de
  l'IDE), sinon les défauts (`npipe:////./pipe/docker_engine`, `unix:///var/run/docker.sock`,
  `~/.docker/run/docker.sock`, OrbStack `~/.orbstack/run/docker.sock`, Colima `~/.colima/default/docker.sock`).
  Contexte `ssh://` → servi par la connexion SSH de l'IDE (§4.7), pas par `bollard` en direct.
- **États** (`DockerState`) : `Running { version, context, endpoint }` · `Stopped { app: Option<StartHint> }` (CLI ou
  application trouvée, moteur muet) · `NotInstalled` · `CliMissing` (moteur joignable, pas de commande : Compose et
  `pull` désactivés avec explication) · `Error { message }`. Badge de la maquette « Engine actif » (texte de la maquette
  conservé *(choix de l'assistant, fidélité)*), sinon « Arrêté » / « Absent ».
- **Démarrer** (`Stopped`) : bouton « Démarrer Docker Desktop » — lance l'application déjà installée
  (Windows : `Docker Desktop.exe` trouvé dans `%LOCALAPPDATA%\Programs\DockerDesktop` ou `%ProgramFiles%\Docker\Docker` ;
  macOS : `open -a Docker` / OrbStack ; Colima : `colima start` dans un terminal visible). Attente du moteur avec
  progression, 120 s au plus.
- **Installer** (`NotInstalled`) : jamais en silence. « Installer Docker Desktop » affiche la commande
  (`winget install -e --id Docker.DockerDesktop` ; macOS `brew install --cask docker` ou OrbStack), confirmation,
  terminal visible ; plus le lien de la page officielle. Docker Desktop demande des droits administrateur et WSL : la
  confirmation le dit.

### 2.3 Modèle et rafraîchissement

- Le cœur détient un **instantané** (`DockerSnapshot` : conteneurs, images, volumes, réseaux) chargé à la première
  ouverture, puis tenu à jour par le flux `/events` (regroupé 200 ms, un seul rechargement en vol, comme le statut Git).
  Flux coupé (moteur redémarré, Docker Desktop mis à jour) → état `Stopped`, reconnexion 1 s, 2 s, 4 s… 30 s ; à la
  reconnexion, instantané rechargé et journaux suivis reconnectés **avec `since` = dernier horodatage reçu** (pas de
  doublons, pas de trou).
- **Statistiques** (CPU %, mémoire : « 1,2 % » de la maquette) : `stats?stream=false` toutes les 2 s, **seulement**
  pour les conteneurs en marche visibles dans un panneau ouvert, 20 au plus *(choix de l'assistant : un flux par
  conteneur coûte cher au moteur)*.
- **Journaux** : un suivi par panneau « Logs » ouvert, tampon circulaire de 10 000 lignes par conteneur dans le cœur
  (horodatage, flux stdout/stderr ; séquences ANSI conservées et rendues), « Suivre » (défilement auto), recherche,
  copier, « Ouvrir dans l'éditeur » (texte lecture seule). Débit de 10 000 lignes/s sans gel : lots de 50 ms vers
  l'interface.
- Les ressources Docker appartiennent au moteur, pas à l'IDE : fermer l'IDE n'arrête rien, **sauf** les bases de test
  temporaires créées par l'IDE (§3.6).

### 2.4 Actions

| Objet | Actions (menus contextuels cscl-ui + boutons) | Confirmation |
|---|---|---|
| Conteneur | Démarrer, Arrêter, Redémarrer, Ouvrir un terminal (`exec` : `bash`, sinon `sh`, dans un terminal du cœur), Journaux, Inspecter (JSON lecture seule), Ouvrir le port dans le navigateur, Copier l'ID / le nom, Se connecter à la base (image connue : postgres, mysql, mariadb, redis → connexion préremplie) | **Supprimer** : nomme le conteneur ; case « supprimer aussi ses volumes anonymes » décochée |
| Image | Mettre à jour (`docker pull`, sortie visible), Copier le nom | Supprimer (liste des conteneurs qui l'utilisent), Nettoyer les images inutilisées (taille récupérée) |
| Volume | Inspecter, Copier le nom | Supprimer (« les données de `<nom>` seront perdues »), Nettoyer |
| Réseau | Inspecter | Supprimer (réseaux par défaut refusés) |
| Compose | `up -d` (tout / un service), `stop`, `restart`, `logs` agrégés | `down` (nomme les conteneurs supprimés) ; `down -v` seulement par une option explicite qui nomme les volumes |

- **Compose** : fichiers détectés par la Phase 3 (`compose.yaml`, `compose.yml`, `docker-compose.y(a)ml`, surcharges),
  services lus dans le fichier ; conteneurs regroupés par l'étiquette `com.docker.compose.project` (maquette
  « COMPOSE · ABSINTHE-DEV 2/3 »), services définis mais non créés affichés grisés. Commandes lancées par la CLI avec
  la commande exacte en infobulle et sortie dans « Sortie › Docker » *(choix de l'assistant : démarrer ou arrêter une
  pile ne détruit rien, pas de confirmation, comme lancer une tâche en Phase 3)*.
- **Confiance** : un fichier Compose d'un dépôt cloné peut monter des dossiers de l'hôte, lancer des images
  arbitraires, ouvrir des ports. Premier `up` d'un fichier que l'IDE n'a pas vu sur cette machine → confirmation qui
  liste services, images, ports publiés et montages de l'hôte ; mémorisée par empreinte (mécanisme de `run.toml`,
  Phase 3) *(choix de l'assistant)*.
- **« Lancement et arrêt des environnements »** (cahier §8) : voir §3.7.

### 2.5 Source d'autocomplétion du terminal

`DockerCompletion: CompletionSource` (point d'extension de la Phase 3) : noms et identifiants courts des conteneurs
(en marche d'abord après `exec`, `logs`, `stop`), images (`repo:tag`), volumes, réseaux, services Compose du projet
(après `docker compose up|logs|restart …`), contextes. Lit **l'instantané en mémoire** : aucune commande lancée pour
compléter (règle de la Phase 3). Pas d'instantané encore → une seule lecture par l'API en arrière-plan (pas un
processus), suggestions dès la frappe suivante. Les marqueurs `known: docker …` des spécifications Fig converties y
sont reliés. Même principe pour `ssh `, `scp `, `sftp ` : hôtes de `~/.ssh/config` et des profils de l'IDE (§4.2).

## 3. Bases de données (crate `absinthe-db`)

### 3.1 Pilotes

| | `sqlx` (plan provisoire) | **Pilotes natifs en protocole texte** (retenu) |
|---|---|---|
| Valeurs d'une requête quelconque | décodage typé : chaque type (énumérations, tableaux, `numeric`, PostGIS, types maison) doit être connu, sinon erreur | PostgreSQL et MySQL renvoient **le texte formaté par le serveur** : tout type s'affiche exactement comme dans `psql` / `mysql` |
| Flux et annulation | flux ; annulation par abandon du futur | `tokio-postgres::simple_query_raw` (flux) + `CancelToken` ; `mysql_async::query_iter` + `KILL QUERY` ; `rusqlite` + `interrupt()` |
| Plusieurs instructions, résultats multiples | limité | natif (protocole simple) |
| Taille | trois pilotes + macros | trois pilotes |

**Décision *(choix de l'assistant)* : `tokio-postgres`, `mysql_async` (MySQL et MariaDB), `rusqlite` (SQLite compilé
dans l'IDE, `bundled`), `redis` — tous compilés dans l'IDE (rien à installer, règle « clé en main ») ; TLS par
`rustls` partout (pas d'OpenSSL à livrer sous Windows), fournisseur crypto `ring` (évite CMake/NASM d'`aws-lc-rs` à la
compilation Windows ; à confirmer en Step 0).** SQLite tourne dans `spawn_blocking`.

### 3.2 Connexions

- **Profil** (`<config>/db/connections.toml` + liaison au projet dans `<données>/projects/<empreinte>/db.toml`) : `id`,
  nom, moteur, hôte, port, base, utilisateur, **`secret = "<référence trousseau>"`** (jamais la valeur), SSL
  (`disable` / `prefer` / `require` / `verify-full` + certificat d'autorité facultatif), tunnel SSH (profil SSH de §4,
  facultatif), chemin du fichier (SQLite), numéro de base (Redis), **lecture seule**, **production**, couleur. Les
  connexions du projet courant viennent en premier dans l'explorateur, les autres sous « Autres ».
- **Saisie** : formulaire ou « Coller une URL » (`postgres://…`, `mysql://…`, `redis://…`, `sqlite:…`) : le mot de passe
  part au trousseau, l'URL n'est gardée nulle part. « Tester la connexion ».
- **Détection** *(choix de l'assistant)* : `DATABASE_URL` / `REDIS_URL` d'un `.env` du projet, services Compose
  d'images connues, fichiers `*.sqlite`, `*.db` du projet (en-tête « SQLite format 3 ») → suggestion « Ajouter la
  connexion » (jamais ajoutée seule ; le mot de passe lu dans `.env` va au trousseau après accord). Menu de
  l'explorateur sur un fichier SQLite : « Ouvrir dans Bases de données ».
- **Lecture seule appliquée par le serveur**, pas seulement par l'interface (maquette : badge « SSH · LECTURE ») :
  PostgreSQL `default_transaction_read_only = on` dans les paramètres de connexion ; MySQL/MariaDB
  `SET SESSION TRANSACTION READ ONLY` ; SQLite `mode=ro` ; Redis : commandes d'écriture refusées par l'IDE (table des
  commandes) et `READONLY` si réplique. Lever la lecture seule = modifier le profil (confirmation).
- **Production** : en-tête de l'éditeur et badge colorés ; **toute** instruction qui écrit est confirmée (§3.4).
- **Sessions** : une connexion par console / fichier SQL ouvert (l'état de session — `BEGIN`, `SET`, tables
  temporaires — se comporte comme dans `psql`), une connexion partagée pour l'explorateur ; toutes détenues par le cœur
  (ADR 0002 : une fenêtre fermée ne coupe rien) ; fermées après 10 min sans usage *(choix de l'assistant)* ; transaction
  ouverte à la fermeture d'une console → avertissement, puis `ROLLBACK` implicite par la fermeture de la connexion.

### 3.3 Exécution et résultats en flux

- `Ctrl+Entrée` (maquette « Exécuter Ctrl ↵ ») : la **sélection**, sinon **l'instruction sous le curseur** ;
  `Ctrl+Maj+Entrée` : tout le fichier. Découpage par `sqlparser` (dialectes PostgreSQL, MySQL, SQLite : chaînes,
  commentaires, `$$…$$`, guillemets inverses) ; repli sur un découpeur lexical si l'analyse échoue. **La requête n'est
  jamais réécrite** (pas de `LIMIT` ajouté : il changerait le sens) *(choix de l'assistant)*.
- **Flux** : le pilote remplit des lots (500 lignes ou 16 ms) ; le cœur garde le résultat, l'interface reçoit les
  **1 000 premières lignes** (réglage), puis « Charger plus » (+1 000) ou « Tout charger » (avec plafond). Le flux est
  **mis en pause** (on cesse de lire le socket : le serveur attend) au-delà de ce qui est demandé, donc la mémoire
  reste bornée quel que soit le nombre de lignes. Plafond mémoire par résultat 64 Mio ; cellule tronquée à 64 Kio à
  l'affichage, valeur complète jusqu'à 1 Mio par « Copier la valeur » / visionneuse. Un résultat en pause est fermé
  par une nouvelle exécution dans la même console, par « Arrêter », ou après 10 min (il retient un instantané et des
  verrous côté serveur) *(choix de l'assistant)*.
- **Annulation** (`Ctrl+F2`, bouton « Arrêter ») : PostgreSQL `CancelToken` ; MySQL/MariaDB `KILL QUERY <id>` par une
  seconde connexion ; SQLite `interrupt()` ; résultat partiel conservé et marqué « annulée ».
- **Cellules** : `NULL` distinct (grisé), texte, binaire (taille + aperçu hexadécimal), JSON (visionneuse indentée).
  Résultats multiples (script) → un onglet par instruction ; instruction sans lignes → « n lignes modifiées ·
  durée ». En-tête de la maquette : « Résultats 5 lignes · 4 ms », « Historique », « Exporter CSV ».
- **Exporter** CSV / JSON / Markdown : lignes chargées, ou « Toute la requête » qui la **réexécute** en flux directement
  vers le fichier (proposé seulement pour une instruction qui ne fait que lire) ; fichier choisi par la boîte native.
- **Expliquer** : `EXPLAIN` (PostgreSQL `EXPLAIN (FORMAT JSON)`, MySQL `EXPLAIN FORMAT=JSON`, SQLite
  `EXPLAIN QUERY PLAN`) affiché en arbre avec coûts ; `EXPLAIN ANALYZE` exécute la requête, donc classé comme elle.

### 3.4 Instructions destructrices

Classement de chaque instruction avant envoi (`sql::classify`) : `Read` · `Write` (`INSERT`, `UPDATE … WHERE`, `DELETE
… WHERE`, `MERGE`, `COPY … FROM`, `CALL` / `DO` / fonctions : inconnues → `Write`) · `Ddl` (`CREATE`, `ALTER` sans
suppression) · **`Destructive`** (`DROP`, `TRUNCATE`, `DELETE` / `UPDATE` **sans `WHERE`**, `ALTER … DROP`, `REVOKE`,
`DROP DATABASE`/`SCHEMA`) · `Transaction` · `Other`. Instruction non analysable → classée par son premier mot-clé,
inconnue → `Write`.

- `Destructive` → **toujours** confirmé, sur toute connexion *(règle de l'auteur)* : la boîte montre l'instruction, la
  connexion (badge production), la raison (« DELETE sans WHERE sur `projects` ») ; pas de « ne plus demander ».
- Connexion **production** → `Write`, `Ddl` et `Destructive` confirmés.
- Connexion **lecture seule** → tout sauf `Read` / `Transaction` refusé avant envoi (et le serveur refuserait).
- Redis : `FLUSHALL`, `FLUSHDB`, `DEL`/`UNLINK` de plus de 10 clés ou par motif, `CONFIG SET`, `SHUTDOWN`, `SCRIPT
  FLUSH` → confirmés ; `KEYS` refusé au profit de `SCAN` (bloque le serveur).

### 3.5 Explorateur, structure, éditeur, historique

- **Explorateur** (maquette, panneau gauche « BASES DE DONNÉES » + « Nouvelle connexion ») : connexion (point d'état,
  badges `PG 17 · DOCKER`, `REDIS`, `SQLITE`, `SSH · LECTURE`, `TEST`) › base › schéma › Tables (compte) / Vues /
  Fonctions (/ Séquences, Déclencheurs) › colonnes. Chargement paresseux par nœud (catalogues : `pg_catalog`,
  `information_schema`, `sqlite_schema` + `pragma table_info`), cache par connexion, « Actualiser ». Menus : Ouvrir
  une console, Afficher les 100 premières lignes (`SELECT * … LIMIT 100` **écrit dans la console**, visible),
  Structure, Copier le nom qualifié, Générer `SELECT` / `INSERT`, Supprimer la table… (instruction `DROP` écrite dans
  la console, donc confirmée à l'exécution — l'IDE n'exécute pas de DDL caché).
- **Structure d'une table** (« Visualisation des schémas ») : colonnes (type, nul, défaut, clé primaire), index,
  clés étrangères (cliquables vers la table cible), contraintes, DDL (`pg_get_*def`, `SHOW CREATE TABLE`, SQL de
  `sqlite_schema`).
- **Éditeur SQL** : fichiers `.sql` du projet et **consoles** par connexion (non versionnées, gardées dans
  `<données>/db/consoles/`) ; CodeMirror `@codemirror/lang-sql` avec le dialecte de la connexion et la **complétion du
  schéma** (tables, colonnes, alias) depuis le cache du cœur ; sélecteur de connexion dans l'en-tête de l'onglet
  (maquette « absinthe-dev · public ») mémorisé par fichier ; instruction courante soulignée ; erreurs du serveur
  positionnées dans le texte quand il donne la position (PostgreSQL).
- **Historique** : `<données>/db/history.sqlite` (par connexion : texte, date, durée, lignes, état), recherche,
  relancer, copier. **Littéraux secrets masqués** avant écriture (`PASSWORD '…'`, `IDENTIFIED BY '…'`, `AUTH` Redis,
  URL avec mot de passe) *(choix de l'assistant)* ; 10 000 entrées par connexion.
- **Redis** : arbre des clés par `SCAN` (motif, séparateur `:` regroupé), type, TTL, taille ; visionneuse par type
  (chaîne / JSON, hash, liste, ensemble, ensemble trié, flux : 1 000 premiers éléments) ; console de commandes
  (complétion des commandes, réponses RESP mises en forme).

### 3.6 Bases de test par Docker (cahier §8 « Environnements de test »)

Bouton de la maquette « Créer une base de test » (« Conteneur Docker temporaire, port, identifiants et variables
d'environnement configurés pour vous ») → boîte : moteur (PostgreSQL, MySQL, MariaDB, Redis), version (liste figée
dans le crate : `postgres:17`, `16` ; `mysql:8.4` ; `mariadb:11` ; `redis:7` — variantes `-alpine` quand elles
existent), nom, **Temporaire** (défaut) ou **Persistante**, variable à écrire (`DATABASE_URL` / `REDIS_URL`).

1. Image absente → `docker pull` (CLI, progression visible).
2. **Port libre** choisi par l'IDE (le port usuel s'il est libre, sinon un port éphémère), publié sur
   **`127.0.0.1` seulement** ; identifiants générés (24 caractères aléatoires) → trousseau.
3. Conteneur créé par l'API avec les étiquettes `dev.absinthe.managed=1`, `dev.absinthe.project=<empreinte>`,
   `dev.absinthe.temporary=0|1` ; persistante → volume nommé `absinthe-<projet>-<nom>` ; temporaire → aucun volume
   nommé (les volumes anonymes de l'image sont supprimés avec le conteneur).
4. Attente de disponibilité (connexion réelle par le pilote, 60 s au plus), puis **connexion ajoutée** à l'explorateur
   (badges `TEST` / `DOCKER`) et à l'environnement « test » du projet (§3.7).
5. **`.env`** : proposition d'écrire la variable → aperçu du diff (ligne ajoutée ou remplacée), accord, écriture par le
   document du cœur. Si `.env` **n'est pas ignoré par Git** (`git check-ignore`), l'aperçu l'avertit en premier
   (le mot de passe serait commité) et propose `.env.local` *(choix de l'assistant)*.
6. **Temporaire = « supprimé à la fermeture »** (maquette) : arrêtée et supprimée à la fermeture du projet ou de l'IDE ;
   la confirmation de fermeture existante (`ConfirmClose`) la nomme. Au démarrage suivant, les conteneurs
   `dev.absinthe.temporary=1` restés (plantage) sont listés et proposés à la suppression, jamais supprimés seuls.
   Les nettoyages ne touchent **que** des ressources portant `dev.absinthe.managed=1`.

### 3.7 Environnements (palette « Environnements »)

*(choix de l'assistant)* Un **environnement** de projet = un nom (`dev`, `test`…), des variables (valeurs simples ou
références au trousseau), des services à démarrer (services Compose, bases de test) et une connexion par défaut ;
stocké dans `<données>/projects/<empreinte>/environments.toml` (jamais dans le dépôt). `dev` existe toujours
(variables de `.env`). « Basculer vers l'environnement test » (palette, sélecteur de la barre d'état) : démarre ses
services s'ils sont arrêtés, et **les nouveaux terminaux et tâches** reçoivent ses variables (les terminaux ouverts sont
signalés « environnement précédent »). Aucun fichier du projet n'est modifié par une bascule.

## 4. SSH et développement distant (crate `absinthe-remote`)

### 4.1 `russh` ou la commande `ssh`

| | **`russh` + `russh-sftp`** (retenu) | `ssh` du système |
|---|---|---|
| Canaux | **une connexion multiplexée** : SFTP, `exec`, PTY, redirections, socket Unix distant | un processus par canal ; `ControlMaster` indisponible avec OpenSSH de Windows → une connexion TCP et une authentification par canal |
| Empreinte d'hôte, phrase secrète, mot de passe, 2FA | dans l'IDE (cartes non bloquantes) | invites dans un terminal ou `SSH_ASKPASS` à écrire |
| Reconnexion, état, délais | maîtrisés | à déduire des processus |
| Configuration de l'utilisateur (`~/.ssh/config`) | sous-ensemble à lire (§4.2) | complète |
| Tests | serveur `russh` dans le test | `sshd` nécessaire |

**Décision *(choix de l'assistant)* : `russh` (Rust pur, asynchrone ; c'est le choix de Tabby), avec la configuration
OpenSSH lue par l'IDE.** Cas non couverts (clé FIDO `sk-*`, GSSAPI, `Match exec`) → message clair et « Ouvrir un
terminal `ssh <hôte>` » (le `ssh` du système dans un terminal local, sans le reste du développement distant).

**Aucun programme installé sur la machine distante** *(choix de l'assistant)* : fichiers par SFTP, commandes par
`exec`, surveillance et recherche par les outils présents (`inotifywait`, `rg`, `git`, `grep`, `find`). Seuls fichiers
écrits par l'IDE à distance : scripts d'intégration du shell dans `~/.cache/absinthe/` (0700) et copies de session des
agents (§4.8). Un petit serveur distant (comme VS Code) serait plus rapide sur les très gros dépôts : évolution possible
derrière le même trait, si les mesures de fin de phase l'exigent.

### 4.2 Profils et configuration

- Sources : `~/.ssh/config` (lu, jamais écrit) + profils de l'IDE (`<config>/ssh/profiles.toml` : nom, hôte, port,
  utilisateur, clé, saut, dossier par défaut — jamais de secret). Directives lues : `Host` (motifs, `!`, `*`, `?`),
  `Include` (globs, relatifs à `~/.ssh`), `HostName`, `User`, `Port`, `IdentityFile` (`~`, `%h`, `%u`, `%r`),
  `IdentitiesOnly`, `IdentityAgent`, `ProxyJump` (chaîne), `ProxyCommand` (exécutée localement, son entrée/sortie sert
  de transport : c'est le fichier de l'utilisateur), `ServerAliveInterval`, `ConnectTimeout`, `UserKnownHostsFile`,
  `StrictHostKeyChecking` (`no` / `accept-new` traités comme `ask` : l'IDE confirme toujours une nouvelle empreinte
  *(choix de l'assistant)*). Directive inconnue → ignorée et listée dans « Sortie › SSH ».
- **Hôtes** : la liste du panneau « SSH et distant » = hôtes nommés (sans joker) de `~/.ssh/config` + profils de l'IDE
  + projets distants récents (maquette `Welcome.png` : « ssh://vps · /srv/dokploy », badge « Distant »).

### 4.3 Authentification et clés d'hôte

- **Ordre** : agent → clés (`IdentityFile`, puis `~/.ssh/id_ed25519`, `id_ecdsa`, `id_rsa`) → clavier interactif
  (2FA) → mot de passe.
- **Agents** : Windows : agent OpenSSH (`\\.\pipe\openssh-ssh-agent` : aussi celui de 1Password, Bitwarden), Pageant,
  `SSH_AUTH_SOCK` / `IdentityAgent` ; macOS : `SSH_AUTH_SOCK` (launchd, Trousseau). Agent absent → on passe aux clés.
  Clés PuTTY `.ppk` : par Pageant ; lecture directe si le crate la permet, sinon message « convertir avec puttygen »
  (Step 0).
- **Phrase secrète, mot de passe, code 2FA** : carte non bloquante dans la fenêtre du projet (comme une permission
  de la Phase 4) ; « Mémoriser dans le trousseau » proposé pour la phrase secrète et le mot de passe, **décoché par
  défaut** ; jamais journalisés.
- **Clés d'hôte** : `known_hosts` de l'utilisateur (`UserKnownHostsFile`, noms hachés compris). Inconnue → carte avec
  l'empreinte SHA-256 et le type de clé, « Faire confiance et se connecter » (ajout dans `~/.ssh/known_hosts`, comme
  `ssh`, la carte le dit) / « Annuler ». **Changée → refus**, avertissement (attaque possible), commande de correction
  affichée (`ssh-keygen -R <hôte>`), aucun bouton pour passer outre. Même règle pour chaque saut de `ProxyJump`.

### 4.4 Connexion, état, reconnexion

- `Connection` détenue par le cœur, partagée par tout ce qui vise cet hôte (projets, terminaux, tunnels BDD, Docker
  distant) ; comptée : fermée 5 min après le dernier utilisateur *(choix de l'assistant)*.
- États : `Connecting` · `NeedsInput { kind }` · `Connected { latency }` · `Reconnecting { attempt, next_in }` ·
  `Failed { reason }`. Maintien de vie toutes les 15 s, coupure constatée après 3 échecs ; reconnexion 1 s, 2 s, 4 s…
  30 s tant qu'un projet distant est ouvert ; agent et clés réutilisés sans rien demander ; mot de passe non mémorisé
  → carte de saisie.
- **Après reconnexion** : SFTP rouvert ; language servers relancés (le superviseur de la Phase 2 renvoie `didOpen` avec
  le texte du cœur) ; tunnels rouverts ; surveillance relancée et **rechargement des dossiers ouverts** (changements
  manqués). Les shells distants sont morts avec la connexion : le terminal garde son historique, affiche « Connexion
  perdue » et propose « Rouvrir » (nouveau shell dans le dernier dossier connu).
- **Documents** : un document distant modifié reste dans le cœur pendant la coupure (marqué « hors ligne » dans
  l'onglet et la barre d'état) ; `Ctrl+S` hors ligne → « Enregistrement à la reconnexion » ; à la reconnexion, le cœur
  compare le fichier distant à la **base** (empreinte et date relevées à l'ouverture ou au dernier enregistrement) :
  inchangé → enregistré ; changé → **confirmation** avec diff (Garder le mien / Prendre le distant / Comparer).
  **Rien n'est perdu** : fermer l'IDE avec des documents hors ligne non enregistrés → la confirmation de fermeture les
  nomme, et le texte est gardé dans `<données>/remote/unsaved/` jusqu'à l'enregistrement *(choix de l'assistant)*.

### 4.5 Hôte du projet : `Fs`, exécution, PTY, lanceurs

Aujourd'hui `src-tauri` tient **un seul** `Arc<dyn Fs>` (`LocalFs`) pour tout. La Phase 5 introduit l'**hôte du projet** :

```rust
pub struct ProjectHost {
    pub id: HostId,                      // Local | Ssh(profil)
    pub fs: Arc<dyn Fs>,                 // LocalFs | RemoteFs (SFTP)
    pub exec: Arc<dyn Exec>,             // processus non interactifs : git, rg, outils, tâches sans PTY
    pub pty: Arc<dyn PtySpawner>,        // terminaux : portable-pty | canal PTY SSH
    pub launcher: Arc<dyn Launcher>,     // language servers et adaptateurs DAP (Phase 2) : local | exec SSH
}
pub trait Exec: Send + Sync {
    fn spawn(&self, program: &str, args: &[String], cwd: &Path, env: &[(String, String)]) -> io::Result<Process>; // Process de la Phase 2, déplacé dans le cœur
}
```

Chaque `Workspace` porte son hôte ; tout ce qui prenait `state.fs` ou lançait un processus local passe par l'hôte du
projet concerné (documents, explorateur, surveillance, LSP, DAP, Git par un `GitRunner` au-dessus d'`Exec`, recherche,
palette, détection et tâches de la Phase 3, terminaux). C'est la tâche de socle de la phase (sans changer le
comportement local, vérifié par la suite de tests existante).

- **Chemins** : un projet distant est identifié par `ssh://<profil>/<chemin absolu>` (projets récents, dispositions,
  fenêtres). Dans le cœur, les chemins distants restent des `PathBuf` POSIX ; **piège Windows** : `Path::join` y insère
  `\` → `RemoteFs` et `Exec` distants normalisent `\` en `/` à leur frontière, et un nom de fichier distant contenant
  `\` est refusé avec un message *(choix de l'assistant)*. Clé d'un document = (hôte, chemin) : le même chemin sur deux
  hôtes donne deux documents.
- **`RemoteFs`** : lecture et écriture SFTP ; `write_atomic` = fichier temporaire voisin + `posix-rename@openssh.com`
  (remplacement atomique ; sans l'extension : sauvegarde `.absinthe-bak`, renommage, suppression), droits conservés ;
  `remove_to_trash` = déplacement dans `~/.local/share/Trash` (spécification XDG) si le dossier existe, sinon
  confirmation « supprimer définitivement » ; lectures regroupées (requêtes SFTP en parallèle, 64 en vol).
  **Écrasement d'un fichier changé à distance** : avant chaque enregistrement, date et taille comparées à la base ;
  différentes → confirmation avec diff (§4.4).
- **Surveillance** : `inotifywait -m -r --format …` lancé par `Exec` s'il existe (Linux), sinon `fswatch` (macOS), sinon
  scrutation toutes les 5 s **des dossiers dépliés et des documents ouverts seulement** *(choix de l'assistant)* ;
  événements passés au `Debouncer` de la Phase 1. Exclusions `.git` / `target` / `node_modules` comme en local.
- **Recherche et index de la palette** : `rg --json` distant s'il existe, sinon `git grep` / `grep -rnIZ` ; liste des
  fichiers par `rg --files`, sinon `git ls-files -co --exclude-standard`, sinon `find` ; résultats convertis au format
  du crate `absinthe-search` ; les documents ouverts modifiés remplacent leurs fichiers comme en local.
- **Git** : `GitRunner` distant (le `git` de la machine distante, sa configuration et ses identifiants) ; « Réessayer
  dans un terminal » ouvre un terminal **distant**.
- **Terminaux** : canal PTY (`TERM=xterm-256color`, redimensionnement), dans le cœur comme les terminaux locaux
  (ADR 0005 : historique gardé, déplacement entre fenêtres) ; intégration du shell (Phase 3) : bash `--init-file`,
  zsh `ZDOTDIR`, fish `--init-command` avec les scripts écrits dans `~/.cache/absinthe/shell/` ; complétion du terminal
  avec `RemoteFs` pour les chemins.
- **Language servers distants** : `SshLauncher` lance le serveur **du `PATH` distant** par `exec` (stdio du canal) ;
  le multiplexeur de la Phase 2 est inchangé ; **traduction des URI** `ssh://vps/srv/x/a.rs` ↔ `file:///srv/x/a.rs` à la
  frontière du cœur. Serveur absent → état « En échec » avec la commande d'installation **distante** (table
  `languages.toml`), confirmée, lancée dans un terminal distant visible. Les serveurs livrés avec l'IDE (Windows/macOS)
  ne sont pas copiés à distance *(choix de l'assistant)*. Débogage distant : l'adaptateur DAP est lancé par le même
  lanceur s'il existe à distance (`codelldb` non copié) ; sinon message.
- **Processus distants** (cahier « Gestion des processus ») : panneau listant `ps -eo pid,ppid,user,%cpu,rss,etime,args`
  (rafraîchi toutes les 3 s panneau ouvert), filtre, processus lancés par l'IDE marqués ; « Terminer » (`SIGTERM`) et
  « Forcer l'arrêt » (`SIGKILL`) confirmés en nommant le processus.
- **Redirections de ports** : une tâche ou un terminal distant qui affiche `http://localhost:NNNN` (détection de la
  Phase 3) → redirection `127.0.0.1:NNNN` locale (port suivant si pris) créée et signalée par une notification
  *(choix de l'assistant, comme VS Code)* ; panneau « Ports » : liste, ouvrir dans le navigateur, ajouter, fermer.

### 4.6 Tunnels SSH des bases de données

Connexion BDD avec un profil SSH → canal `direct-tcpip` vers `hôte:port` vu depuis la machine distante, exposé sur un
port local éphémère **lié à `127.0.0.1`** (comme `ssh -L`), fermé avec la connexion BDD. Le pilote se connecte au port
local (même code pour les quatre moteurs) *(choix de l'assistant ; `tokio-postgres` accepterait un flux direct, pas
`mysql_async`)*.

### 4.7 Docker sur la machine distante

Projet distant (ou contexte Docker `ssh://`) → panneau Docker branché sur `/var/run/docker.sock` de l'hôte par un canal
`direct-streamlocal@openssh.com`. Le socket Docker vaut un accès administrateur : **jamais** exposé sur un port TCP
local ; `bollard` reçoit le canal par son transport personnalisé si le crate le permet (Step 0), sinon par un pipe nommé
Windows / socket Unix **réservé à l'utilisateur** (ACL / dossier 0700) *(choix de l'assistant)*. Compose distant :
`docker compose` lancé par `Exec` distant. Bases de test sur l'hôte distant : même flux que §3.6, ports publiés sur le
`127.0.0.1` distant et atteints par tunnel.

### 4.8 Agents distants (suite de la Phase 4)

Un projet distant peut lancer une session d'agent : l'agent (installé sur la machine distante, détecté par `exec`)
tourne par l'`Exec` distant, sa **copie de session** est un worktree Git distant (`~/.absinthe/worktrees/<empreinte>/<nom>`,
`git worktree add` par le `GitRunner` distant), les propositions se calculent en lisant base / agent / utilisateur par
`RemoteFs`. Projets distants **hors Git** : pas de session d'agent en Phase 5 (copie de dossier distante non écrite)
*(choix de l'assistant)*. Installation de l'agent distant : commande de la table `agents.toml`, affichée, confirmée,
terminal distant visible.

## 5. Interfaces des crates

```rust
// absinthe-docker
pub async fn detect(env: &DetectEnv) -> DockerState;
pub struct Engine { /* bollard */ }
impl Engine {
    pub async fn snapshot(&self) -> Result<DockerSnapshot, DockerError>;
    pub fn events(&self) -> impl Stream<Item = Result<EngineEvent, DockerError>>;      // reconnecté par l'appelant (`Watcher`)
    pub async fn act(&self, target: Target, action: Action) -> Result<(), DockerError>;   // start | stop | restart | remove { volumes }
    pub fn logs(&self, id: &str, since: Option<Timestamp>, follow: bool) -> impl Stream<Item = Result<LogLine, DockerError>>;
    pub async fn stats_once(&self, ids: &[String]) -> Vec<Stats>;
    pub async fn exec_tty(&self, id: &str, shell: &[&str], size: (u16, u16)) -> Result<ExecTty, DockerError>; // lecteur, écrivain, resize
}
pub mod compose { pub fn command(file: &Path, project: &str, action: ComposeAction) -> Vec<String>; }  // commande affichée puis lancée
pub mod provision { pub fn plan(spec: &ProvisionSpec, used_ports: &dyn Fn(u16) -> bool) -> ProvisionPlan; pub async fn run(engine, plan, secret: &str) -> Result<ProvisionedDb, DockerError>; }

// absinthe-db
#[async_trait] pub trait DbDriver: Send + Sync { async fn connect(&self, p: &Profile, secret: Option<&str>, addr: SocketAddr) -> Result<Box<dyn DbSession>, DbError>; }
#[async_trait] pub trait DbSession: Send {
    async fn children(&mut self, node: &NodePath) -> Result<Vec<Node>, DbError>;     // explorateur paresseux
    async fn table(&mut self, t: &TableRef) -> Result<TableInfo, DbError>;           // colonnes, index, clés, DDL
    fn execute(&mut self, sql: &str, sink: BatchSink) -> QueryHandle;                // lots en flux, pause / reprise
    fn canceller(&self) -> Box<dyn Cancel>;
    fn dialect(&self) -> Dialect;
}
pub enum Cell { Null, Text(String), Bytes { len: usize, head: Vec<u8> }, Truncated { head: String, len: usize } }
pub mod sql { pub fn split(d: Dialect, text: &str) -> Vec<Stmt { range, kind: StmtKind }>; pub fn classify(d: Dialect, stmt: &str) -> StmtKind; pub fn mask_secrets(stmt: &str) -> String; }
pub mod redis_kv { /* scan, value(key) -> RedisValue, command(argv) -> Resp, is_write(argv) */ }

// absinthe-remote
pub mod config { pub fn resolve(host: &str, files: &SshFiles) -> Result<HostConfig, ConfigError>; }
pub struct Connection { /* russh, état observable */ }
impl Connection {
    pub async fn open(cfg: HostConfig, prompts: Arc<dyn Prompter>, known: KnownHosts) -> Result<Arc<Connection>, SshError>;
    pub fn state(&self) -> watch::Receiver<ConnState>;
    pub async fn sftp(&self) -> Result<RemoteFs, SshError>;
    pub fn exec(&self) -> SshExec;  pub fn pty(&self) -> SshPty;  pub fn launcher(&self) -> SshLauncher;
    pub async fn forward_local(&self, to: (String, u16)) -> Result<LocalForward, SshError>;   // 127.0.0.1:port éphémère
    pub async fn stream_local(&self, path: &str) -> Result<ChannelStream, SshError>;
}
pub trait Prompter: Send + Sync { fn ask(&self, q: Prompt) -> BoxFuture<'static, Option<Answer>>; }  // empreinte, phrase secrète, mot de passe, 2FA
```

## 6. Sécurité

- **Secrets** : trousseau (`secrets.rs` de la Phase 4, service `AbsintheIDE`) seulement : `db/<id>`, `ssh/<profil>/password`,
  `ssh/<clé>/passphrase`, `provision/<conteneur>`. Fichiers de configuration = références. Valeurs jamais renvoyées à
  l'interface (« Afficher le mot de passe » d'une base de test = copie dans le presse-papiers par le cœur, effacée
  après 30 s *(choix de l'assistant)*). URL de connexion affichées masquées (`postgres://user:•••@…`). Test qui analyse
  tous les fichiers écrits pendant la suite (`secrets::never_written_to_disk`, valeurs sentinelles).
- `.env` : seule exception volontaire (l'utilisateur accepte d'y écrire `DATABASE_URL`) ; avertissement s'il n'est pas
  ignoré par Git (§3.6).
- **SSH** : empreintes jamais acceptées en silence, jamais d'outrepassement d'une clé changée ; pas de `ForwardAgent` ;
  redirections liées à `127.0.0.1` ; `ProxyCommand` seulement depuis la configuration de l'utilisateur, jamais depuis un
  dépôt.
- **Docker** : socket jamais exposé en TCP ; ports des bases de test sur `127.0.0.1` ; confiance par empreinte des
  fichiers Compose d'un dépôt ; nettoyages limités aux ressources étiquetées par l'IDE.
- **BDD** : lecture seule appliquée par le serveur ; destructrices toujours confirmées ; TLS `verify-full` proposé par
  défaut pour une connexion distante sans tunnel ; certificat invalide → refus avec explication (pas d'option
  « ignorer » cachée : `require` sans vérification reste un choix explicite du profil).
- **Réseau** : aucune connexion au démarrage ; connexions ouvertes par une action (ouvrir un projet distant, déplier une
  connexion, ouvrir le panneau Docker).

## 7. Flux cœur ↔ interface

| Domaine | Commandes Tauri (toutes `async`) | Événements cœur |
|---|---|---|
| Docker | `docker_state`, `docker_start_app`, `docker_install_command`, `docker_snapshot`, `docker_act(target, action)`, `docker_logs_follow(id) -> stream`, `docker_logs_stop`, `docker_exec_terminal(id)`, `docker_inspect(target)`, `compose_run(file, action)`, `compose_command_line(file, action)` | `DockerState`, `DockerSnapshot`, `DockerStats`, `DockerLogs { stream, lines }` |
| BDD | `db_connections`, `db_save(profile)`, `db_test(profile)`, `db_set_secret(id)`, `db_children(conn, node)`, `db_table(conn, t)`, `db_execute(console, sql, range) -> query`, `db_more(query, n)`, `db_cancel(query)`, `db_close_result`, `db_export(query, format, path, whole)`, `db_explain`, `db_history(conn, filter)`, `redis_scan`, `redis_value`, `redis_command` | `DbConnState`, `DbBatch { query, rows }`, `DbQueryState { query, state, rows, duration }`, `DbConfirm { request, stmt, reason }` |
| Bases de test, environnements | `provision_plan(spec)`, `provision_run(plan)`, `env_preview(var, value) -> diff`, `env_apply`, `environments_list`, `environment_switch(name)` | `ProvisionProgress`, `EnvironmentChanged` |
| SSH, distant | `ssh_hosts`, `ssh_profile_save`, `ssh_connect(host)`, `ssh_answer(prompt, answer)`, `remote_open(uri)`, `remote_pick_folder(host, path)`, `remote_processes(host)`, `remote_kill(host, pid, signal)`, `ports_list`, `port_forward_add/remove` | `SshState { host, state }`, `SshPrompt`, `RemoteProcesses`, `PortsChanged`, `DocOffline` |

Toute ressource longue (suivi de journaux, requête, connexion BDD ou SSH, tunnel, redirection) appartient au cœur et
survit à la fenêtre qui l'a lancée (ADR 0002). Aucun verrou `Core` pendant un `await`.

## 8. Interface (règles de l'auteur, maquettes jet-01)

- **Disposition « Données »** (maquette `Data.png`, ajoutée au sélecteur « Disposition ») : à gauche « BASES DE
  DONNÉES » (arbre, « + » Nouvelle connexion, « Créer une base de test » et son texte en bas) ; au centre l'éditeur SQL
  (onglets `sql projets-récents.sql`, `sql console`, puce de connexion « absinthe-dev · public », bouton accent
  « Exécuter » avec `Ctrl ↵` en touches) et « Résultats » dessous (compteur, durée, Historique, Exporter CSV, grille
  virtualisée en police fixe, nombres à droite, `NULL` grisé) ; à droite « DOCKER » (badge d'état, onglets
  Conteneurs / Images / Volumes / Réseaux, groupes Compose avec `n/m`, lignes nom + `image · port → port`, CPU %, bouton
  arrêter / démarrer, groupe « AUTRES », badge `TEST` « temporaire · supprimé à la fermeture ») et « Logs · <conteneur> »
  avec « Suivre ». Barre d'activité : icônes « Bases de données », « Docker », « SSH et distant » (déjà dessinées sur
  toutes les maquettes) ouvrent leur panneau.
- **Grille de résultats** : virtualisée en lignes **et** en colonnes (même technique que l'historique Git, Phase 3),
  largeur de colonne mesurée sur les 200 premières lignes puis ajustable, sélection de cellules / lignes / colonnes,
  copier (TSV, CSV, JSON, `INSERT`), visionneuse de cellule, tri local des lignes chargées (le tri serveur = SQL écrit).
- **SSH et distant** (pas de maquette dédiée : composé avec les éléments de `Data.png` et `Welcome.png`, captures
  soumises à l'auteur) : panneau « HÔTES » (point d'état, latence, « Se connecter », « Ouvrir un dossier distant… »,
  « Nouveau terminal », « Processus », « Ports »), sélecteur de dossier distant (SFTP), cartes d'empreinte / phrase
  secrète / mot de passe ; projet distant : nom `vps:/srv/dokploy` dans la barre de titre, indicateur dans la barre
  d'état (« ssh · vps · 24 ms », « reconnexion dans 4 s »), pastille « hors ligne » sur les onglets concernés. Accueil :
  « Se connecter en SSH » et projets récents distants (badge « Distant »).
- **Palette** : groupe « Environnements » (« Basculer vers l'environnement <nom> » + badge `service · Docker`, maquette
  `Palette.png`), commandes Docker (« Démarrer postgres », « Journaux de redis »…), connexions (« Ouvrir une console SQL
  sur <connexion> »), hôtes (« Se connecter à <hôte> », « Ouvrir un dossier distant sur <hôte> »).
- **Entrées visibles et raccourcis** (`BINDINGS` source unique, infobulles, Réglages, menus contextuels cscl-ui avec
  raccourcis en touches) *(choix de l'assistant, sûrs sur AZERTY, vérifiés contre `BINDINGS` et la carte de touches par
  défaut de CodeMirror)* :

| Action | Entrées | Raccourci |
|---|---|---|
| Panneau Bases de données | barre d'activité, palette | `Ctrl+Maj+D` |
| Panneau Docker | barre d'activité, palette | `Ctrl+Maj+U` |
| Panneau SSH et distant | barre d'activité, palette, accueil | `Ctrl+Maj+H` |
| Exécuter l'instruction / la sélection | bouton « Exécuter », menu de l'éditeur SQL | `Ctrl+Entrée` (éditeur SQL) |
| Exécuter tout le fichier | menu du bouton « Exécuter », menu de l'éditeur | `Ctrl+Maj+Entrée` (éditeur SQL) |
| Arrêter la requête | bouton « Arrêter » | `Ctrl+F2` (portée requête, comme « Arrêter » de la Phase 3) |
| Expliquer | menu du bouton « Exécuter », menu de l'éditeur | — |
| Charger plus / Exporter / Historique | en-tête des résultats | — |
| Suivre les journaux | « Suivre » | — |
| Basculer d'environnement | palette, barre d'état | — |

- **Menus contextuels** partout : nœuds de l'explorateur BDD, cellules / lignes / en-têtes de la grille, entrées de
  l'historique, conteneurs / images / volumes / réseaux / groupes Compose, lignes de journaux, hôtes, processus,
  ports, onglets de console SQL.
- Français ; jamais « CoreSys » ; fidélité `Data.png` (clair et sombre), méthode de `HANDOFF.md` (captures 1440×900
  comparées, chaque écart corrigé) ; aucun élément de bibliothèque non stylé (boîtes de dialogue, menus natifs).

## 9. Budgets *(proposés par l'assistant, mesurés en fin de phase)*

| Mesure | Budget |
|---|---|
| Démarrage de l'IDE | + < 10 ms (aucune connexion Docker, BDD ou SSH) |
| Docker : événement → liste à jour (100 conteneurs) | < 150 ms |
| Journaux : 10 000 lignes/s pendant 10 s | interface à 60 i/s, mémoire bornée (10 000 lignes) |
| Requête : premier lot reçu → affiché | < 50 ms |
| Grille : 100 000 lignes × 30 colonnes chargées | défilement 60 i/s, mémoire de la vue < 80 Mo |
| Résultat de 10 millions de lignes (« Charger plus » jamais cliqué) | mémoire du cœur < 64 Mio, annulation < 500 ms |
| Explorateur : schéma de 5 000 tables déplié | < 300 ms |
| Distant (lien de 50 ms) : ouvrir un fichier de 100 Kio / l'enregistrer | < 300 ms / < 300 ms |
| Distant : dossier de 1 000 entrées déplié | < 400 ms |
| Distant : frappe dans un terminal → écho | latence réseau + < 5 ms |
| Distant : coupure constatée / reconnexion après retour du réseau | < 45 s / < 5 s |
| Mémoire par connexion SSH ouverte (hors processus distants) | < 15 Mo |
| Installateur | + < 15 Mo (pilotes, `russh`, `bollard`) |

## 10. Ce qui est vérifiable sur cette machine (Windows, sans les comptes ni les serveurs de l'auteur)

- **SQLite** : toujours (compilé dans l'IDE) ; toute la logique commune des BDD (flux, pause, annulation, historique,
  classement des instructions, export) se teste d'abord sur SQLite.
- **Docker** : Docker Desktop est installé mais **arrêté**. Tests unitaires sur un faux moteur (serveur HTTP de test
  qui imite l'API : listes, `/events` coupé puis repris, journaux) ; tests d'intégration `#[ignore]` lancés par
  `ABSINTHE_TEST_DOCKER=1` quand le moteur répond. **Pour les vérifications, l'assistant peut démarrer Docker Desktop
  (déjà installé, application de l'utilisateur) et l'arrête ensuite s'il l'a démarré** *(choix de l'assistant ; aucune
  installation)*. Images tirées : `postgres:17-alpine`, `mysql:8.4`, `mariadb:11`, `redis:7-alpine`, `alpine` (et
  l'image `sshd` de test, ci-dessous) ; **seules les ressources étiquetées `dev.absinthe.test=1` sont supprimées** à la
  fin ; les autres conteneurs de l'auteur ne sont jamais touchés ni arrêtés.
- **PostgreSQL, MySQL, MariaDB, Redis** : par ces conteneurs de test (sans Docker : tests `#[ignore]`, signalés dans la
  liste de vérification) ; jamais d'installation de serveur sur la machine.
- **SSH** : (1) serveur `russh` dans les tests (SFTP sur un dossier temporaire, `exec`, PTY, `direct-tcpip`,
  clés d'hôte connue / inconnue / changée, mot de passe, clavier interactif) ; (2) agent de test (`russh` agent sur un
  pipe nommé / socket du scratchpad) pour `ssh::agent_auth` ; (3) **hôte Linux réaliste** : conteneur de test construit
  depuis `crates/remote/tests/sshd/Dockerfile` (Debian slim, `openssh-server`, bash, git, `inotify-tools`, ripgrep),
  publié sur `127.0.0.1`, clé de test générée dans le scratchpad, `known_hosts` temporaire → projet distant complet,
  terminal, Git, recherche, coupure simulée (`docker pause` / `restart` du conteneur), tunnel BDD vers un conteneur
  Postgres du même réseau. **Jamais** les clés, `known_hosts` ou hôtes de l'auteur (`~/.ssh`) ; `HOME`/`USERPROFILE`
  temporaires dans les tests. Le service `ssh-agent` de Windows reste arrêté (le démarrer change le système).
- **Pageant, agent OpenSSH de Windows réel, Trousseau macOS, OrbStack/Colima, un vrai serveur de l'auteur (« vps »),
  latence réelle** → `docs/checklists/phase5.md` (auteur).
- Latence simulée pour les budgets distants : relais TCP de test qui retarde chaque paquet de 25 ms (aller-retour 50 ms).
