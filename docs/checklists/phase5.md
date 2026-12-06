# Phase 5 — liste de vérification de l'auteur (Docker, bases de données, SSH)

Ce que l'assistant n'a pas pu faire seul ou pas fait du tout. Cocher au fur et à mesure.

## Docker (5a)

- [ ] Docker Desktop (Windows), OrbStack et Colima (Mac) : le panneau (`Ctrl+Maj+O`) détecte le moteur, liste les
  conteneurs, journaux, terminal dans un conteneur, Compose.
- [ ] Manquants du plan (Task 2) : entrées dynamiques de la palette, suppression d'images / volumes / réseaux, ports et
  montages Compose dans la confirmation, recherche dans les journaux, ouverture des journaux dans l'éditeur ; les
  couleurs ANSI sont retirées ; pas de panneau « dockerLogs » séparé.
- [ ] Raccourci : `Ctrl+Maj+O` (au lieu de `Ctrl+Maj+U`, en conflit sur macOS).

## Bases de données (5b)

- [ ] PostgreSQL, MySQL, MariaDB, Redis réels (pas seulement les conteneurs de test) : connexion, structure, requêtes,
  annulation, lecture seule, production, TLS (`verify-full` pour un hôte distant).
- [ ] Le panneau « Bases de données » et la boîte « Créer une base de test » n'ont pas de maquette précise
  (`Data.png` ne montre que l'explorateur et l'éditeur) : à valider.
- [ ] Captures 1440×900 clair et sombre comparées à `Data.png` (je n'ai comparé qu'à 1280×720, sombre).
- [ ] « Créer une base de test » : image téléchargée, port libre, mot de passe au trousseau, base supprimée à la
  fermeture du projet (temporaire) ou gardée (persistante), `.env` : aperçu et avertissement si non ignoré.
  Le mot de passe est tiré d'un générateur non cryptographique (`shortcut:` dans `db.rs`) : base liée à `127.0.0.1`.
- [ ] Environnements : la liste ne se remplit que par `env_save` (aucun éditeur dans l'interface : le sélecteur de la
  barre d'état n'apparaît qu'avec au moins deux environnements).
- [ ] Écarts de conception assumés (Tasks 5 et 6) : structure d'une table dans l'explorateur (pas de panneau
  `dbTable`), confirmation renvoyée par `db_run` (pas d'événement `DbConfirm`), résultats dans le panneau console (pas
  de `dbResults`), pas d'arbre d'`EXPLAIN`, grille virtualisée en lignes seulement, pas de « Filtrer par cette valeur »,
  pas d'entrées dynamiques de palette « Ouvrir une console SQL sur … », pas d'association des fichiers `.sql`, disposition
  « Données » non ajoutée, export relancé (limité par le plafond mémoire du flux), tunnel SSH « disponible avec le
  développement distant » (voir plus bas).

## SSH et développement distant (5c) — **partiellement fait**

Fait et testé (crate `absinthe-remote`) : lecture de `~/.ssh/config` (Include, jokers, `!`, jetons, `ProxyJump`
lu), `known_hosts` (noms hachés, `[hôte]:port`, `@revoked`), connexion `russh` (clé d'hôte inconnue = décision de
l'utilisateur, clé changée = refus quoi qu'il réponde, mot de passe et phrase secrète demandés, jamais gardés), SFTP
(`RemoteFs` : écriture atomique, droits conservés, lien suivi à l'écriture), `exec` en flux, URI de serveurs de
langage. Les tests contre un vrai `sshd` sont `#[ignore]` (`ABSINTHE_TEST_SSHD=127.0.0.1:2222`, image
`crates/remote/tests/sshd/Dockerfile`).

**Pas fait** :

- [ ] **Projet distant, premier jet** : « Se connecter en SSH » (accueil) demande l'hôte (liste de `~/.ssh/config`) et
  un dossier absolu, pose les questions (clé d'hôte, phrase secrète, mot de passe) dans la boîte, puis ouvre
  `ssh://hôte/dossier`. Les chemins distants du cœur sont `/@ssh/<hôte>/…` (`core::host::virtual_path`) : `Path::join`
  & co. fonctionnent, `RoutingFs` envoie chaque chemin à son hôte (test réel contre `sshd`). **Jamais essayé dans
  l'interface** (pas de session SSH réelle ici) : à vérifier (explorateur, ouvrir/enregistrer un fichier).
  Ne passent **pas** encore par l'hôte (ils lisent le disque local, donc inertes ou en erreur sur un projet distant) :
  surveillance des fichiers, Git, détection / tâches, recherche, serveurs de langage, terminal, agents, bases.
- [ ] Task 9 : pas d'agent SSH (Pageant, agent OpenSSH de Windows), pas de `ProxyJump` / `ProxyCommand` à la connexion
  (lus dans la configuration, pas utilisés), pas de clavier interactif, pas de reconnexion automatique, pas de
  redirection de ports (`forward`).
- [ ] Task 10 : pas de PTY distant, de lanceur de serveurs de langage, de Git, de surveillance (`inotifywait`), de
  recherche ni de liste de fichiers distants.
- [ ] Task 11 : seule la boîte « Se connecter en SSH » existe (pas de panneau Hôtes, hors ligne, processus, ports,
  indicateur de la barre d'état, badge « Distant », reconnexion).
- [ ] Task 12 : tunnels des bases, Docker et agents distants.
- [ ] Vérifications réelles prévues : Pageant et agent OpenSSH de Windows, Trousseau macOS, un vrai serveur, coupure
  Wi-Fi réelle, tunnel vers une vraie base en lecture seule.

## Accueil (12b)

- [ ] Comparer à `Welcome.png` / `Welcome.light.png` à 1440×900 (clair et sombre).
- [ ] Absents volontairement : « Nouveau projet depuis un modèle » (décision de l'auteur en attente), « Se connecter en
  SSH » (Task 11), choix du thème (retiré à la demande de l'auteur : le thème se règle dans Réglages), cases « Suggéré »
  de la carte de détection (aucune action réelle derrière), progression de `git clone` affichée mais sans pourcentage.
- [ ] « Réglages » est une entrée de la colonne de gauche (la maquette n'en a pas) : à valider.

## Corrections demandées en cours de route

- [ ] Markdown : les blocs de code sont colorés comme dans l'éditeur (Rust, TS/JS/JSX/TSX, JSON, CSS, HTML, YAML,
  TOML, shell, PowerShell, Python, Go, diff) ; les images ne sont toujours pas chargées (texte alternatif) et le HTML
  brut reste affiché comme du texte : le rendu n'égale pas encore celui de GitHub.
- [ ] « Ouvrir dans la même fenêtre fait crash » : **non reproduit** (ouvrir un projet dans la fenêtre d'un autre,
  avec ou sans seconde fenêtre, a fonctionné dans l'instance de vérification) ; donnez les étapes ou le message.
- [ ] Interface agent compressée : la colonne « Plan » n'apparaît plus qu'à partir de 800 px (au lieu de 560) et les
  boutons de la carte des modifications passent à la ligne ; non vérifié visuellement (aucun agent installé ici).
