# Phase 3 — liste de vérification

Colonne **Windows (assistant)** : vérifié par l'assistant (tests du cœur, ou app isolée pilotée par CDP, sans souris), avec la référence de la vérification. Colonnes **souris** et **Mac** : à remplir par l'auteur (OK / KO + remarque).

## Intégration du shell (Task 11)

États lisibles dans les événements `terminalShell` du cœur (puis par les suggestions du terminal, Task 12). Aucun fichier de l'utilisateur n'est écrit : les scripts sont dans `<données>/shell/`.

| Vérification | Windows (assistant) | Windows souris | Mac |
|---|---|---|---|
| PowerShell 5.1, stratégie `Restricted` : `Get-ExecutionPolicy` répond `Restricted`, états invite → saisie → exécution → invite, la commande dans l'historique du projet | OK (test `powershell_integration_under_restricted_policy`, app isolée) | | — |
| PowerShell sans PSReadLine (lecteur d'écran) ou Entrée liée par l'utilisateur à un script : l'état reste « invite » (pas de suggestions), jamais « saisie » pendant une commande | OK sans PSReadLine (test `powershell_without_enter_hook_never_reports_input`) ; Entrée par script non vérifiable ici | | |
| PowerShell : le profil de l'utilisateur est chargé (son invite, ses alias) ; une invite oh-my-posh / starship garde son indicateur d'erreur et n'est pas marquée deux fois ; une touche Entrée liée par l'utilisateur à un script garde son action | invite enveloppée vérifiée ; pas de profil sur cette machine, ni oh-my-posh | | |
| Git Bash : `~/.bashrc` lu, états autour d'une commande, `vim` → exécution, `:q` → saisie ; dossier courant en chemin Windows | OK (test `git_bash_integration_and_vim`, app isolée) | | — |
| Chemin avec espaces et accents (dossier du projet, `<données>`) | OK (tests du cœur) | | |
| « Intégration du shell » désactivée → nouveau terminal lancé comme en Phase 1 (le shell seul, sans argument) | OK (app isolée) | | |
| pwsh 7 (« Réglages › Terminal › Shell › PowerShell 7 ») : mêmes vérifications que PowerShell 5.1 | absent de cette machine (arguments couverts par `powershell_args_use_encoded_command`) | | |
| zsh (macOS) : `echo $ZDOTDIR` donne la valeur de l'utilisateur (vide s'il n'en a pas), son `.zshenv` et son `.zshrc` sont lus (un alias à lui marche), `echo $HISTFILE` donne son fichier (`~/.zsh_history`), pas `<données>/shell/zsh/…`, et ↑ rappelle ses commandes d'avant, états autour d'une commande, `vim` → exécution, thème (powerlevel10k, starship) intact | — (absent ; `zsh_zdotdir_is_restored`) | — | |
| bash de macOS : `~/.bashrc` lu, états, `vim` → exécution | — | — | |
| fish : `config.fish` lu, son `fish_prompt` gardé (avec le statut de la dernière commande), états autour d'une commande | absent de cette machine (`fish_init_command_sources_script`) | | |

## Autocomplétion du terminal (Task 12)

Les « générateurs » des spécifications Fig ne sont jamais exécutés (test `script_generators_are_never_run`). Touches interceptées seulement menu ouvert ; `Ctrl+Espace` seulement quand le shell attend une saisie.

| Vérification | Windows (assistant) | Windows souris | Mac |
|---|---|---|---|
| `pnpm -C ui ` → scripts de `ui/package.json` en tête ; `cargo t` → `test` ; `cargo test -p ` → membres ; `git checkout ` → branches puis fichiers ; `cd "docs/` → dossiers | OK PowerShell 5.1 et Git Bash (app isolée, CDP) | | |
| Tab / Entrée acceptent, ↑ ↓ choisissent, Échap ferme sans être envoyé au shell ; menu fermé : Tab, Entrée, ↑ ↓, Échap vont au shell | OK PowerShell (PSReadLine : Échap efface la ligne seulement menu fermé) | | |
| `vim` (Git Bash), `Read-Host` (PowerShell) : aucun menu, aucune touche interceptée (Ctrl+Espace, Tab, Échap vont au programme) | OK | | |
| Menu du terminal : « Suggestions » (case = réglage), « Afficher les suggestions » `Ctrl+Espace` ; clic sur une ligne du menu | OK | | |
| Thème clair et sombre | OK (captures) | | |
| zsh (macOS) : `pnpm `, `git checkout `, `cd ~/` ; `vim` : aucun menu ; un thème (powerlevel10k, starship) n'est pas gêné | — (absent) | — | |
| bash de macOS, fish : mêmes vérifications | — (absent) | — | |

## Fin de phase : souris, macOS et flux réels (Task 13)

Ce que l'assistant ne peut pas produire : une vraie souris (déplacement de fenêtre par le système, glisser de dockview
entre fenêtres), un Mac, un shell absent de cette machine, un appel à GitHub ou à un remote avec les identifiants de
l'auteur, un téléchargement réel de MinGit dans le dossier de données de l'app. Chaque ligne dit comment vérifier et ce
qu'on doit voir.

| Vérification (comment → résultat attendu) | Windows (assistant) | Windows souris | Mac |
|---|---|---|---|
| **pwsh 7** : « Réglages › Terminal › Shell › PowerShell 7 », nouveau terminal ; `git checkout `, `pnpm -C ui ` → menu de suggestions comme sous PowerShell 5.1 ; `Read-Host` → aucun menu ; son profil (`$PROFILE`) chargé | absent de cette machine | | |
| **zsh / fish** : lignes « zsh » et « fish » des sections Task 11 et Task 12 ci-dessus | — | — | |
| **`xcode-select`** (Mac sans outils de ligne de commande, ou après `sudo xcode-select --switch` vers un dossier vide) : ouvrir un dépôt → panneau Git « Git n'est pas installé », **aucune** boîte « Installer les outils de développement » ouverte par l'IDE seul ; « Installer Git sur le système » → confirmation montrant `xcode-select --install`, lancé dans un terminal visible ; après installation, « Réessayer » → panneau Git normal | — (absent) | — | |
| **osxkeychain** : dépôt HTTPS dont l'identifiant est dans le trousseau → « Récupérer », « Pull », « Push » réussissent sans aucune saisie dans l'IDE ; identifiant retiré du trousseau → bandeau « Git demande des identifiants qu’aucun gestionnaire n’a fournis. » avec « Réessayer dans un terminal », qui ouvre un terminal où git demande l'identifiant | — | — | |
| **`Cmd+K`** (Mac) : ouvre la palette sur « Tout », `Cmd+P` sur « Fichiers », `Cmd+Maj+P` sur « Commandes » ; l'infobulle du champ de la barre de titre affiche `⌘K` ; `Cmd+Maj+G` / `Cmd+Maj+H` / `Cmd+Maj+F` / `Cmd+Maj+J` ouvrent Git, Historique, Rechercher, Dépendances ; aucun ne déclenche un raccourci du système | — | — | |
| **Glisser un panneau latéral** (Explorateur, Git, Historique, Rechercher, Dépendances, Exécution) par son titre : vers un autre groupe, en partage d'écran, parmi les éditeurs (il devient un onglet), vers la 2ᵉ fenêtre, lâché sur le bureau (nouvelle fenêtre) ; la barre d'activité l'affiche / le masque où qu'il soit ; disposition retrouvée après redémarrage | glisser simulé par les événements de dockview (Task 8b) | | |
| **Barre de titre** : déplacer la fenêtre en la saisissant au-dessus des îlots, entre eux, autour du champ de la palette et aux deux extrémités ; un îlot ou un bouton ne déplace jamais la fenêtre ; même chose dans la fenêtre d'accueil | zones vérifiées par `data-tauri-drag-region` (Task 8b), pas le déplacement réel | | |
| **Double-clic** sur une zone libre de la barre de titre → agrandit ; second double-clic → restaure (Mac : même comportement que le double-clic d'une barre de titre native, réglage « Double-cliquer sur la barre de titre » du système) | non vérifiable sans souris | | |
| **`gh` sur le vrai dépôt** (branche de test poussée) : carte « Pull request » de l'historique → numéro, état, vérifications ; « Créer une pull request » → confirmation montrant la commande `gh pr create …`, la PR apparaît sur GitHub (la fermer ensuite) ; « Ouvrir dans le navigateur » ; `gh` déconnecté (`gh auth logout`) → la carte propose « Se connecter » (`gh auth login` tapé dans un terminal) | `gh` simulé dans les tests ; aucune création réelle | | |
| **MinGit** (Windows sans git : `PATH` sans git, ou « Réglages › Git › chemin » vers un dossier vide) : panneau Git « Git n'est pas installé » → « Installer Git pour AbsintheIDE » → confirmation (~50 Mo), téléchargement, empreinte vérifiée, ligne `git` dans « Réglages › Modules » et source « MinGit de l’IDE » dans « Réglages › Git » ; panneau Git actif sans redémarrer ; « Désinstaller » dans Modules → retour au message | téléchargement et empreinte vérifiés dans un dossier de données de test (Task 3) | | — |
| **Confiance, dépôt fraîchement cloné** (`git clone` d'un dépôt avec `build.rs` ou des scripts `postinstall`, hors des dossiers de confiance) : bandeau « Ce projet peut exécuter du code… », badge « Mode restreint » ; rust-analyzer non démarré, panneau Git « Git est désactivé en mode restreint », ▶ grisé avec l'infobulle « Faire confiance au projet pour exécuter » ; « Faire confiance » → bandeau et badge disparaissent, rust-analyzer et Git démarrent **sans recharger la fenêtre** ; « Faire confiance au dossier parent » absent pour un dossier directement sous `C:\`, le dossier de l'utilisateur ou Téléchargements | OK par CDP (Task 14, dépôt témoin `t14/clone`) | | |
| **« Rester en mode restreint »** : le bandeau se ferme dans cette fenêtre, le badge reste, rien ne démarre ; une 2ᵉ fenêtre du même projet ou une réouverture du projet remontre le bandeau ; clic sur le badge → même choix | OK par CDP (Task 14) | | |
| **Captures maquettes** : comparer à la souris l'écran Git et la palette avec `docs/design/jet-01/screens/Git.png` et `Palette.png` (clair et sombre) ; écarts relevés par l’assistant dans la section suivante | captures CDP 1440×900 (Task 13) | | |

## Écarts avec les maquettes Git et Palette (Task 13)

Captures de l'instance isolée (release, CDP `shotat` 1440×900), ce dépôt ouvert, comparées à
`docs/design/jet-01/screens/Git.png` / `Palette.png` et à `Git.light.html` / `Palette.light.html` rendus par Edge sans
interface (`scripts/test/compare-mockup.py`). Rien n'est corrigé dans cette tâche : chaque écart est classé
**à corriger** (vague de corrections de fin de phase ou Phase 7 Task 1, au choix du contrôleur), **autre phase**, ou
**justifié** (état des données, choix déjà pris). Les écarts sont les mêmes en clair et en sombre, sauf mention.

### Git (écran Git, panneau Git + diff + Historique)

| # | Écart (maquette → app) | Classement |
|---|---|---|
| G1 | Largeurs par défaut : Git 299 → 396 px, Historique 356 → 392 px, diff central 680 → 554 px | **corrigé** (vague finale) : fermer ou ouvrir un groupe ne redistribue plus la place à parts égales (dockview `Sizing.Distribute`) ; colonnes latérales, Historique et panneaux du bas gardent leur taille, l'éditeur absorbe la différence. Recapture 1440×900 : Git 297, diff 697, Historique 357 px |
| G2 | En-tête du diff tronqué : le bouton « Indexer » / « Retirer de l'index » est coupé (« In ») à 1440 px, faute de place | **corrigé** (vague finale) : en-tête replié selon la largeur du panneau (requêtes de conteneur) : révisions raccourcies puis masquées sous 560 px, segments « Côte à côte / Unifié » sous 500 px (toujours dans le menu contextuel), +/− sous 420 px ; nom raccourci en dernier ; flèches et bouton du fichier jamais coupés (vérifié à 735, 395 et 195 px de large) |
| G3 | Le diff a un onglet dockview « Diff · phase3.md » au-dessus de sa barre (maquette : une seule barre nom · révisions · +/− · segments · flèches · bouton) | justifié : l'onglet est la poignée de glisser (liberté des panneaux, Task 8b) |
| G4 | Barre de titre : îlot « Disposition : Code » absent, « 2 fenêtres » → « 1 fenêtre » ; le champ de la palette s'élargit d'autant | autre phase : dispositions nommées non planifiées en phases 1–3 (à placer, Phase 7) ; nombre de fenêtres = état |
| G5 | Historique : loupe, « Actualiser » et fermer (×) dans l'en-tête, absents de la maquette | justifié : chaque action a une entrée visible (règle de l'auteur) |
| G6 | Historique : titres de commit sur une ligne avec « … » (maquette : retour à la ligne, lignes de hauteur variable) | justifié : lignes de hauteur fixe pour la liste virtualisée (Task 5, 5 000 commits fluides) |
| G7 | Historique : ligne HEAD sans fond accent (maquette : la ligne sélectionnée est surlignée) | justifié : aucune ligne sélectionnée dans la capture (état) |
| G8 | Carte Pull request : « aucune pull request pour main » + « Créer une pull request » (maquette : « BROUILLON #12 », 2 vérifications) | justifié : état réel du dépôt |
| G9 | Panneau Git : « Rédiger le message avec un agent » absent | autre phase (Phase 4, agents) |
| G10 | Worktrees : pas de ligne « agent/monitor-fallback » ni badge « CLAUDE CODE » | autre phase (Phase 4) |
| G11 | Section « Non suivis » en plus ; « Stash » absente | justifié : sections affichées selon l'état (pas de stash ici, fichiers non suivis présents) |
| G12 | Bouton « Commit (0 fichier) » pâle (maquette : « Commit (2 fichiers) » vif) | justifié : rien d'indexé, bouton désactivé |
| G13 | Barre d'activité : icônes Base de données, Docker, Agent absentes ; Dépendances, Routes, Terminal en plus ; badge Git 8 au lieu de 4 | autre phase (4–5) pour les absentes ; badge = état |
| G14 | Barre d'état : pas de « ↑1 ↓0 », « rust-analyzer ✓ », « tauri dev · :1420 », position du curseur, encodage, langage | justifié : `main` sans branche amont (↑↓ masqués), aucun éditeur au focus, aucune tâche lancée, rust-analyzer non démarré (aucun fichier Rust ouvert) |
| G15 | Diff : texte Markdown sans coloration (maquette : Rust coloré) | justifié : fichier `.md` comparé (contenu) |
| G16 | Clair : fil du graphe vert clair (maquette claire : vert foncé) | **non reproduit** (vague finale) : le fil suit `--color-accent`, #4f7a12 en clair (calculé `rgb(79, 122, 18)`), le vert foncé de la maquette ; recapture contre `Git.light.html` identique |

### Palette (`Ctrl+K`, `test`)

| # | Écart (maquette → app) | Classement |
|---|---|---|
| P1 | Onglet « Agents », groupes « Agents » et « Environnements », indice « # agents » du pied absents | autre phase (Phase 4 agents, Phase 5 environnements) |
| P2 | « Scripts et tâches » : maquette `cargo test -p absinthe-core` en tête ; app : trois `pnpm run test`, les tâches Cargo n'apparaissent qu'en tapant `cargo test` | **corrigé** (vague finale) : à score égal, les tâches du projet (`run.toml`, Cargo, Tauri, uv) avant les scripts de paquet, chaque source à tour de rôle ; recapture : `cargo test -p absinthe-core`, `pnpm run test`, `cargo test -p absinthe-dap` (maquette : cargo, pnpm, cargo) |
| P3 | Libellé `pnpm run test` (maquette `pnpm test`) | justifié : la commande réellement lancée |
| P4 | « Commandes » : correspondances floues faibles (« Fermer tous les onglets », « Routes Next.js » pour `test`) ; maquette : « Tests : relancer le dernier », « Tests : exécuter le test sous le curseur » | **corrigé** (vague finale) : score minimal par mot (16 par lettre + la moitié des bonus d'un mot entier) ; `test` ne liste plus « Fermer tous les onglets » ni « Routes Next.js ». Les commandes de tests de la maquette n'existent pas encore (lanceur de tests non planifié en phase 3) |
| P5 | « Projets récents » listés pour `test` parce que le chemin complet correspond (`…\Temp\…`) | **corrigé** (vague finale) : nom d'abord (flou), chemin seulement si le nom ne correspond pas et alors mot pour mot ; `test` ne trouve plus `…\Temp\…` |
| P6 | Palette plus haute (~756 px contre ~595 px) : 5 fichiers et les projets récents au lieu d'un fichier | justifié : contenu (le dépôt a plus de fichiers `*test*`) ; la hauteur suit le contenu jusqu'au maximum |
| P7 | Badges de droite (raccourci, `↵`) décalés de ~10 px vers la gauche par la gouttière de la barre de défilement | **corrigé** (vague finale) : gouttière de la barre fine de cscl-ui (10 px) toujours réservée et placée sur la marge droite de 6 px et le bord ; lignes à 7 px du bord à gauche comme à droite, avec ou sans barre ; recapture : badges alignés sur la maquette (sombre et clair) |
| P8 | Position (haut à 92 px), largeur 680, rayon, bordure, ombre, onglets, pied « naviguer / exécuter / actions » | conformes |
