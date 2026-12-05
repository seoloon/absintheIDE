# Bonus — Build distant : plan d'implémentation

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Statut :** facultatif, bonus hors phases (demande de l'auteur, 2026-12-05). **Prérequis : Phase 5, Task 9 (connexion SSH) et
les parties `exec`, `pty` et `fs` de la Task 10.** Ce n'est pas exécutable avant.

**Goal :** depuis le PC, un clic lance le build du projet en local **et** sur le Mac en même temps, montre les deux en direct,
puis rapatrie les artefacts du Mac dans un dossier choisi.

**Architecture :** pas de serveur à nous. Le Mac sert par son SSH intégré (« Session à distance »), Absinthe sur le PC s'y
connecte par la couche `absinthe-remote` de la Phase 5. Le code part en **pack Git incrémental** (instantané de la copie de
travail, dépôt de l'utilisateur intact), le build tourne dans un PTY distant affiché comme un terminal du cœur, et les
artefacts reviennent par SFTP.

**Tech Stack :** `absinthe-remote` (`russh`, `russh-sftp`, Phase 5), `absinthe-git` (`GitRunner`), `absinthe-project` (tâches,
détection), terminaux du cœur (ADR 0005), React (`ui/src/remote-build/`).

**Spec :** pas de conception séparée. La section « Faisabilité » ci-dessous en tient lieu et doit être validée par l'auteur.

---

## Faisabilité : l'idée de départ confrontée

**Verdict : faisable, et petit (6 tâches) *une fois la Phase 5c faite*.** Avant, il faudrait réécrire le client SSH. Trois
points de l'idée de départ changent.

| Idée de départ | Problème | Ce qu'on fait |
|---|---|---|
| Un « serveur Distant Build » dans Absinthe sur le Mac, avec mot de passe | Écrire notre serveur, c'est écrire nous-mêmes l'authentification, le chiffrement et la protection contre la force brute, ouvrir un port de plus, et garder Absinthe ouvert en permanence sur le Mac. | macOS a déjà ce serveur : **SSH** (Réglages › Général › Partage › Session à distance), éprouvé depuis 25 ans. La Phase 5 apporte déjà le client (empreinte d'hôte, clé, agent, mot de passe). Sur le Mac, Absinthe propose seulement un écran **« Recevoir des builds »** qui vérifie que SSH est actif, ouvre le bon réglage, et affiche l'adresse et l'empreinte à comparer depuis le PC. Absinthe n'a pas besoin de tourner sur le Mac pendant le build. |
| « Accessible » | Hors du réseau local, le Mac est derrière une box (NAT). Ouvrir le port 22 sur Internet est déconseillé. Un Mac en veille ne répond pas. | Réseau local : `mon-mac.local` (Bonjour) suffit. Ailleurs : Tailscale ou un équivalent (adresse fixe, aucun port ouvert), indiqué dans l'écran du Mac. La traversée de NAT par Absinthe est un **non-objectif**. Veille : on indique le réglage « Réveil pour l'accès réseau ». |
| Envoyer le code (« aucune idée ») | **Copier les fichiers tels quels casse le build** : (a) les fins de ligne CRLF de Windows donnent `#!/bin/sh\r` et cassent les scripts ; (b) Windows n'a pas de bit exécutable, donc `gradlew` et les scripts répondent « Permission denied » ; (c) recopier tout change toutes les dates, et cargo ou vite recompilent alors tout à chaque build. `rsync` n'existe pas sous Windows. | **Git sert de transport** sans toucher au dépôt : un index temporaire prend un instantané de la copie de travail (modifications non commitées et fichiers non suivis mais non ignorés compris). `git add` normalise en LF et garde les modes de l'index. On crée un commit sans parent et sans ref, puis un pack incrémental (seulement ce qui a changé depuis le dernier envoi) qui passe par le canal SSH. Sur le Mac, `git checkout -f` dans `~/.absinthe/builds/<id>` ne réécrit que les fichiers changés et laisse `target/` et `node_modules/` intacts. Les caches survivent, donc les builds suivants sont incrémentaux. |
| Lancer le build sur le Mac | Une commande SSH ne charge pas le `PATH` de l'utilisateur : `~/.cargo/bin` et Homebrew sont absents. | La commande passe par `$SHELL -lc` (shell de connexion). Les outils (Rust, Node, Xcode CLT) doivent être installés sur le Mac. Absinthe vérifie leur présence (`command -v`) et nomme ceux qui manquent, sans les installer. |
| Signer l'app sur le Mac | Par SSH, le trousseau est verrouillé, donc `codesign` échoue avec `errSecInternalComponent`. | Cette erreur est reconnue dans la sortie. Le bouton « Déverrouiller le trousseau » lance `security unlock-keychain` dans le terminal distant, et l'auteur y tape son mot de passe. Il ne passe jamais par Absinthe et n'est jamais stocké. |
| Dossiers du Mac | Par SSH, macOS refuse l'accès au Bureau, à Documents et à Téléchargements (TCC) sans « Accès complet au disque » pour `sshd`. | La copie vit dans `~/.absinthe/builds/`, qui n'est pas protégé. Rien à régler. |
| « Progression sur les 2 appareils » | Il n'existe pas de pourcentage universel : npm, vite et gradle n'en donnent pas. Afficher le build sur l'écran du Mac obligerait Absinthe à y être ouvert et ajouterait un second canal. | Sur le PC, deux terminaux côte à côte (local, Mac), en PTY : couleurs et barre de cargo telles quelles. Un bandeau donne l'état, la durée et `n/m` quand cargo l'affiche (`Building [===> ] 120/340`). **L'écran du Mac n'affiche rien** (décision n° 1 ci-dessous). |
| Rapatrier « les artefacts » | Ils ne se devinent pas de façon fiable. Un `.app` est un dossier avec des liens symboliques et des métadonnées, qu'une copie vers Windows abîme. | Motifs par projet, préremplis selon la détection : Tauri `src-tauri/target/release/bundle/{dmg,macos}/*`, Cargo `target/release/<bin>`, sinon `dist/**`. Seuls les fichiers modifiés **depuis le début du build** sont rapatriés. Un dossier (`.app`) est zippé sur le Mac par `ditto -c -k --keepParent`, qui garde tout. Le transfert passe par SFTP, avec contrôle d'empreinte (`shasum -a 256`), et va dans `<dossier choisi>/<projet>-<AAAAMMJJ-HHMMSS>/` : aucune collision possible. |
| Arrêter, ou deux PC sur un même Mac | — | Fermer le canal PTY envoie SIGHUP au groupe de processus. Si le groupe vit encore, on le tue par son PID noté au lancement. Un verrou `mkdir ~/.absinthe/builds/<id>/.lock` refuse un second build simultané, en nommant l'autre machine. |
| Sécurité | SSH ouvre **tout** le compte Mac, pas « seulement des builds ». Le build exécute les scripts du projet sur le Mac. | Une clé plutôt qu'un mot de passe, conseillée dans l'écran du Mac. Un compte Mac dédié est possible mais pas exigé. La confiance du projet (Phase 3 §12) est exigée avant tout envoi. La commande distante est montrée et confirmée la première fois puis à chaque changement (cahier §7, §11, mécanisme de `run.toml`). |

**Limites v1 (non-objectifs) :** projet hors Git (refusé avec un message, comme les agents distants de la Phase 5 §4.8),
sous-modules et Git LFS (refusés avec un message s'ils sont détectés), machine de build sous Windows, plusieurs machines
distantes à la fois, traversée de NAT, installation des outils sur le Mac.

**Décisions de l'auteur à prendre avant exécution :**
1. Pas d'affichage sur l'écran du Mac, tout se voit depuis le PC. *(proposé : oui)*
2. Projet sous Git obligatoire. *(proposé : oui)*
3. Réglages du build distant (hôte, commandes, motifs, dossier) stockés **dans Absinthe** par projet, et non dans
   `.absinthe/run.toml` : le dossier de destination dépend de la machine. *(proposé : oui)*
4. Pas de maquette pour ce panneau : il suit le style des panneaux existants (Tâches, Cargo), à valider à l'écran.

## Global Constraints

- Interface en français ; toute action a une entrée visible (menu Projet + palette « Build distant ») ; clavier AZERTY.
- Aucune connexion réseau au démarrage de l'IDE. La connexion se fait au clic « Build distant ».
- Toute commande exécutée sur le Mac est affichée et confirmée la première fois, puis à chaque changement (cahier §7, §11).
- Projet de confiance exigé (`absinthe_core::trust`) avant l'envoi du code.
- Secrets : trousseau (`keyring`), comme la Phase 5. Le mot de passe du trousseau macOS ne transite jamais par Absinthe.
- Le dépôt local n'est jamais modifié : ni `.git/index`, ni ref, ni HEAD, ni copie de travail. Seuls des objets Git
  inaccessibles sont ajoutés, et le `gc` les ramasse.
- Dossier distant : `~/.absinthe/builds/<empreinte du chemin local>/` ; éditeur Seoloon, aucune trace CoreSys.
- Réactivité : rien de bloquant dans une commande Tauri ; l'envoi et le build sont annulables à tout moment.

## Review Focus

1. **Mac injoignable ou en veille au clic** : le build local part quand même. Le côté Mac affiche « Mac injoignable »,
   avec l'adresse essayée et le conseil sur la veille. → test `run::unreachable_host_keeps_local_build` (Task 5).
2. **Connexion coupée en plein build** : côté Mac « Connexion perdue », build distant tué par SIGHUP, aucun artefact
   partiel dans le dossier choisi, build local intact. → test `artifacts::no_partial_file_on_drop` (Task 4) et
   `run::drop_marks_remote_lost` (Task 3).
3. **Premier envoi d'un gros dépôt** (fichiers binaires suivis) : octets envoyés visibles, annulable, et le pack
   partiel est jeté côté Mac. → test `sync::cancelled_push_leaves_previous_checkout` (Task 2).
4. **Deux builds sur la même copie du Mac** : le second est refusé avec le nom de la machine qui tient le verrou ;
   un verrou dont la machine n'est plus là est repris après confirmation. → test `run::lock_refuses_second_build` (Task 3).
5. **Fichier local CRLF ou exécutable** : arrive en LF et exécutable sur le Mac. → test
   `snapshot::crlf_normalized_and_exec_bit_kept` (Task 1).

---

### Task 1 : Instantané Git de la copie de travail et pack incrémental

**Files :**
- Create : `crates/git/src/snapshot.rs`, `crates/git/tests/snapshot.rs`
- Modify : `crates/git/src/lib.rs`

**Interfaces :**
- Consomme : `GitRunner::run` (`crates/git/src/runner.rs`).
- Produit :
  ```rust
  pub struct Snapshot { pub commit: String }              // commit sans parent, sans ref
  pub async fn snapshot(git: &dyn GitRunner, repo: &Path) -> Result<Snapshot, GitError>;
  pub async fn pack(git: &dyn GitRunner, repo: &Path, new: &str, last: Option<&str>) -> Result<Vec<u8>, GitError>;
  pub fn unsupported(repo: &Path) -> Option<&'static str>; // « sous-modules » | « Git LFS » | None
  ```
- `snapshot` : copie de `.git/index` dans un fichier temporaire, puis avec `GIT_INDEX_FILE=<temp>` : `git add -A` et
  `git write-tree`. Ensuite `git -c user.name=Absinthe -c user.email=build@absinthe.invalid commit-tree <tree> -m build`.
  Le fichier temporaire est supprimé dans tous les cas.
- `pack` : `git pack-objects --stdout --thin --revs` avec `new` et `^last` sur l'entrée standard. Si `last` n'existe plus
  (ramassé par le `gc`), on refait sans `^last` (pack complet).
- `unsupported` : `.gitmodules` présent, ou `filter=lfs` dans `.gitattributes`.

- [ ] **Step 1 :** tests sur un dépôt temporaire avec le vrai `git` → `snapshot::includes_uncommitted_and_untracked`
  (fichier modifié, fichier non suivi présents dans `git ls-tree -r <commit>` ; fichier ignoré absent),
  `snapshot::crlf_normalized_and_exec_bit_kept` (`core.autocrlf=true`, fichier CRLF → blob sans `\r` ; script en
  `100755` dans l'index → `100755` dans l'arbre), `snapshot::repo_untouched` (empreinte de `.git/index`, `git for-each-ref`
  et `HEAD` identiques avant/après), `pack::incremental_is_smaller` (un fichier changé → pack < 10 % du complet),
  `pack::missing_last_falls_back_to_full` → échouent.
- [ ] **Step 2 :** implémenter → passent.
- [ ] **Step 3 :** `cargo test -p absinthe-git` vert ; **Commit** `feat(git): instantane de la copie de travail et pack incremental`

### Task 2 : Synchronisation vers le Mac

**Files :**
- Create : `crates/remote/src/build/mod.rs`, `crates/remote/src/build/sync.rs`, `crates/remote/tests/build_sync.rs`
- Modify : `crates/remote/src/lib.rs`

**Interfaces :**
- Consomme : `Exec` de l'hôte distant (Phase 5 Task 10, `SshExec`), `snapshot` et `pack` (Task 1).
- Produit :
  ```rust
  pub fn remote_dir(local_root: &Path) -> String;          // "~/.absinthe/builds/<sha256(chemin) 16 hex>"
  pub async fn push(exec: &dyn Exec, dir: &str, pack: Vec<u8>, commit: &str, progress: impl Fn(u64), cancel: CancellationToken) -> Result<(), SyncError>;
  pub enum SyncError { NoGit /* Xcode CLT absent */, Cancelled, Remote(String) }
  ```
- `push` lance `mkdir -p <dir> && cd <dir> && (test -d .git || git init -q) && git index-pack --stdin --fix-thin` en lui
  passant le pack, puis `git -c core.autocrlf=false checkout -q -f --detach <commit>`. Le dernier commit envoyé est gardé
  dans le `Store` du cœur par (projet, hôte) ; s'il manque côté Mac (`index-pack` échoue), on renvoie un pack complet.

- [ ] **Step 1 :** tests avec le serveur de test de la Phase 5 (`exec` de commandes locales, dossier temporaire)
  → `sync::first_push_checks_out_tree`, `sync::second_push_rewrites_only_changed` (date d'un fichier inchangé conservée,
  fichier supprimé localement absent), `sync::ignored_build_dirs_untouched` (`target/x` créé côté « Mac » survit),
  `sync::cancelled_push_leaves_previous_checkout`, `sync::no_git_is_named` → échouent → code → passent.
- [ ] **Step 2 :** `cargo test -p absinthe-remote` vert ; **Commit** `feat(remote): envoi du code par pack git vers la machine de build`

### Task 3 : Build distant dans un PTY

**Files :**
- Create : `crates/remote/src/build/run.rs`, `crates/remote/tests/build_run.rs`

**Interfaces :**
- Consomme : `PtySpawner` distant (`SshPty`, Phase 5), `Terminals` du cœur, `remote_dir` (Task 2).
- Produit :
  ```rust
  pub fn remote_line(dir: &str, command: &str) -> String;           // exec "$SHELL" -lc 'cd <dir> && echo $$ > .absinthe-pid && <command>'
  pub async fn missing_tools(exec: &dyn Exec, tools: &[&str]) -> Vec<String>;  // `$SHELL -lc 'command -v …'`
  pub async fn lock(exec: &dyn Exec, dir: &str, machine: &str) -> Result<LockGuard, Locked { by: String }>;
  pub fn cargo_progress(line: &str) -> Option<(u32, u32)>;          // "Building [==>  ] 120/340: …" → (120, 340)
  pub const KEYCHAIN_LOCKED: &str = "errSecInternalComponent";
  pub enum RemoteState { Syncing { sent: u64 }, Building { progress: Option<(u32, u32)> }, Done { ok: bool, secs: u64 }, Lost, Unreachable { host: String } }
  ```
- Outils attendus selon la détection (`ProjectProfile`) : `cargo` si Cargo, `node` et le gestionnaire de paquets si
  Node, `xcrun` si Tauri.
- Arrêt : fermer le canal, puis `kill -TERM -$(cat .absinthe-pid)` si le groupe vit encore 2 s plus tard.

- [ ] **Step 1 :** tests purs `run::remote_line_quotes_command` (apostrophes, `$`, espaces), `run::cargo_progress_parsed`
  (avec et sans codes de couleur, ligne sans barre → `None`) ; tests avec le serveur de test `run::lock_refuses_second_build`,
  `run::stale_lock_taken_over` (le PID noté ne vit plus, `kill -0` échoue → verrou repris après confirmation),
  `run::missing_tools_named`, `run::stop_kills_group`, `run::drop_marks_remote_lost` → échouent → code → passent.
- [ ] **Step 2 :** `cargo test -p absinthe-remote` ; **Commit** `feat(remote): build distant dans un terminal, verrou et arret`

### Task 4 : Rapatriement des artefacts

**Files :**
- Create : `crates/remote/src/build/artifacts.rs`, `crates/remote/tests/build_artifacts.rs`
- Modify : `crates/project/src/detect/mod.rs` (fonction `default_artifacts`)

**Interfaces :**
- Consomme : `Exec` et `RemoteFs` (Phase 5), `ProjectProfile`.
- Produit :
  ```rust
  pub fn default_artifacts(p: &ProjectProfile) -> Vec<String>;      // Tauri : src-tauri/target/release/bundle/dmg/*, src-tauri/target/release/bundle/macos/*.app ; Cargo : target/release/<bin> ; sinon dist/**
  pub struct Artifact { pub remote: String, pub dir: bool, pub size: u64 }
  pub async fn find(exec: &dyn Exec, dir: &str, globs: &[String], since_epoch: u64) -> Result<Vec<Artifact>, String>;
  pub async fn fetch(exec: &dyn Exec, fs: &dyn Fs, a: &Artifact, dest: &Path, cancel: CancellationToken) -> Result<PathBuf, String>;
  ```
- `find` : globs développés par le shell distant (`$SHELL -lc`, `setopt nullglob` / `shopt -s nullglob`), filtrés par
  `stat -f %m` ≥ `since_epoch`.
- `fetch` : un dossier est d'abord zippé (`ditto -c -k --keepParent <x> <x>.zip`, puis le zip est rapatrié) ; écrit dans
  `<dest>.part`, contrôle `shasum -a 256` contre l'empreinte locale, renomme, et supprime le `.part` en cas d'échec.
  Le dossier de sortie est `<dossier choisi>/<projet>-<AAAAMMJJ-HHMMSS>/`.

- [ ] **Step 1 :** tests `artifacts::defaults_per_profile`, `artifacts::only_newer_than_build_start`,
  `artifacts::dir_is_zipped` (faux `Exec` qui enregistre la commande `ditto`), `artifacts::hash_mismatch_removes_part`,
  `artifacts::no_partial_file_on_drop` → échouent → code → passent.
- [ ] **Step 2 :** tests verts ; **Commit** `feat(remote): rapatriement des artefacts du build distant`

### Task 5 : Commandes Tauri, panneau « Build distant » et écran « Recevoir des builds »

**Files :**
- Create : `src-tauri/src/remote_build.rs`, `ui/src/remote-build/{RemoteBuildPanel.tsx,ReceiveBuilds.tsx,remoteBuild.test.ts}`
- Modify : `src-tauri/src/lib.rs` (commandes), `crates/core/src/events.rs` (`CoreEvent::RemoteBuild { workspace, state: RemoteState }`),
  menu Projet, palette, `ui/src/settings/` (onglet « Recevoir des builds », macOS uniquement)

**Interfaces :**
- Consomme : Tasks 1 à 4, `Tasks::prepare` (Phase 3, build local), profils SSH (Phase 5 Task 11), `trust`.
- Produit (commandes Tauri) :
  ```rust
  remote_build_start(window: WindowId, host: String, local: Option<String>, remote: String, artifacts: Vec<String>, dest: PathBuf) -> Result<(), String>
  remote_build_stop(window: WindowId) -> Result<(), String>
  remote_build_config(window: WindowId) -> Result<Option<RemoteBuildConfig>, String>   // gardé dans le Store, par projet
  receive_builds_status() -> ReceiveStatus { ssh_on: bool, address: String, fingerprint: Option<String> }  // macOS
  ```
- `remote_build_start` vérifie la confiance, l'absence de sous-modules et de LFS, et la commande distante (confirmation
  si nouvelle ou changée). Le build local part immédiatement ; côté Mac s'enchaînent connexion → `missing_tools` → verrou
  → instantané → envoi → build → artefacts.
- Panneau : deux terminaux côte à côte (« Ce PC », « <hôte> »), un bandeau d'état par côté (état, durée, `n/m`), boutons
  « Arrêter », « Ouvrir le dossier des artefacts » et « Déverrouiller le trousseau » (visible quand `KEYCHAIN_LOCKED`
  apparaît).
- `receive_builds_status` (macOS) : `ssh_on` = connexion TCP à `127.0.0.1:22` réussie ; adresse
  `scutil --get LocalHostName` + `.local` ; empreinte `ssh-keygen -lf /etc/ssh/ssh_host_ed25519_key.pub`.
  Bouton « Ouvrir les réglages de partage » : `x-apple.systempreferences:com.apple.Sharing-Settings.extension`.

- [ ] **Step 1 :** test Rust `run::unreachable_host_keeps_local_build` (hôte injoignable → état `Unreachable`, le build
  local reçoit bien son terminal) ; test UI `remoteBuild.test.ts` (bandeau : `Building {progress: [120,340]}` affiche
  « 120/340 », `Lost` affiche « Connexion perdue ») → échouent → code → passent.
- [ ] **Step 2 :** les 4 commandes habituelles (`HANDOFF.md`) ; **Commit** `feat(remote-build): panneau build distant et ecran recevoir des builds`

### Task 6 : Vérification réelle PC → Mac (auteur)

**Files :**
- Create : `docs/checklists/bonus-build-distant.md`
- Modify : `docs/superpowers/plans/README.md` (statut)

- [ ] **Step 1 :** checklist pour l'auteur : activer la Session à distance, comparer l'empreinte affichée sur les deux
  machines, lancer depuis le PC le build d'AbsintheIDE lui-même (`npm run tauri build`) en local et sur le Mac, vérifier
  le `.dmg` dans le dossier choisi, modifier un fichier, relancer (build Mac incrémental, quelques secondes d'envoi),
  couper le Wi-Fi du Mac en plein build (Review Focus 2), mettre le Mac en veille (Review Focus 1).
- [ ] **Step 2 :** **Commit** `docs: checklist du build distant`
