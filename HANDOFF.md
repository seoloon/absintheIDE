# HANDOFF : migration Tauri → GPUI, parité visuelle (étape 1b)

État au 2026-12-09, fin de session. Branche locale `migration-gpui`, dernier commit `65148ff`. **Rien n'est poussé ni fusionné.**
L'arbre de travail est propre, hormis ce fichier et `scripts/test/gpui-parity/`.

Lire aussi `docs/migration-gpui.md` (le plan : étapes, décisions, mesures) et `CLAUDE.md` (règle des langues).

---

## 1. Ce que l'auteur demande (ses mots, à respecter à la lettre)

- « tu t'arrêtes pas tant que l'app ne ressemble pas à 99% à la version Tauri »
- « c'est une migration intégrale […] on reproduis tout au milimètre près ». La règle du cahier §15 (pas d'interface
  décorative) **ne s'applique pas** : chaque élément de l'UI Tauri est reproduit, même si sa fonction n'est pas encore portée.
- « Base toi sur l'UI de la branche main et "traduis" la en GPUI ». La référence est le **code UI** (`ui/src/**/*.tsx`, les CSS,
  et la bibliothèque `ui/node_modules/@coresys/cscl-ui/dist/**.js`), **pas** les maquettes `docs/design/jet-*`, qui ont dérivé.
  `ui/` est quasi identique entre `main` et `migration-gpui` : lire l'arbre de travail suffit.
- « faut faire tous les écrans possible. Les menus, les submenus, les pop-up, les fenêtres, les modals etc... Tout de A à Z. »
- « ne t'arrêtes pas avant d'avoir finie » ; mode autonome (« full-auto ») : pas de questions, avancer, et ne signaler à la fin
  que ce que l'auteur doit regarder.

## 2. Règles permanentes

- **Langues** : aucun texte visible en dur. Chaque clé existe dans `locales/en.json` **et** `locales/fr.json`.
  - En Rust : `absinthe_i18n::tr!("cle")` ou `tr!("cle", nom = valeur)`, avec une clé littérale, jamais dans un `const`.
  - Pluriels : `absinthe_i18n::trn!("x_one", "x_other", n)`, ajouté dans cette session (`crates/i18n/src/lib.rs`, `is_one` : le
    français met 0 et 1 au singulier).
  - Vérification : `cargo test -p absinthe-i18n`.
  - Réutiliser les clés de l'UI Tauri (même nom), n'en créer que si elles manquent.
- **Builds sur D: seulement**, jamais dans le temp de C: (disque plein) :
  - Commande : `export CARGO_TARGET_DIR=D:/DEV/_build/absinthe && cargo build -p absinthe-app` (profil debug).
  - Binaire : `D:\DEV\_build\absinthe\debug\absinthe-gpui.exe`.
  - Pas de release sans raison (trop de disque).
- **Captures** : seulement la fenêtre de l'app (PrintWindow, CDP), **jamais l'écran entier** : les autres fenêtres de l'auteur
  sont privées.
- **Git** :
  - Un commit par morceau terminé, message en français sans accents, au style des précédents
    (`feat(app): panneau X comme X.tsx (…)`).
  - Terminer le message par `Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>` (ou le modèle utilisé).
  - Signature GPG : si elle échoue, ne **jamais** la contourner. Noter le commit dans `.superpowers/pending-commits.md`.
  - **Demander avant tout push ou merge.**
  - Attention aux fichiers parasites : `git status` avant `git add -A`.
- **Éditeur** : Seoloon. N'ajouter aucune trace de CoreSys (le nom du paquet `@coresys/cscl-ui` existe déjà, ne pas en ajouter).
- **Clavier AZERTY** : toute action a un point d'entrée visible.
- **Raccourcis de code** : une fonction non portée garde son entrée visible, inerte ou grisée, avec un commentaire
  `// shortcut: <limite>, <quand la lever>`. Il y en a 39 dans `crates/app/src` (`grep -rn "shortcut:" crates/app/src`).

## 3. Outils de comparaison (copiés dans `scripts/test/gpui-parity/`)

Ils écrivent dans `D:\DEV\_build\scratch\out` (hors du dépôt) ; les données de l'instance GPUI de test sont dans
`D:\DEV\_build\scratch\data`.

### Côté Tauri (la référence)

- **Instance de référence :** une instance Tauri release tourne déjà :
  - commande : `D:\DEV\_build\absinthe\release\absinthe.exe D:\DEV\AbsintheIDE\crates\core` ;
  - CDP ouvert sur le port 9222 (lancée avec `WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS=--remote-debugging-port=9222`) ;
  - fenêtre de 1280×720 en px CSS ;
  - **elle utilise le vrai dossier de données de l'auteur** : remettre en état tout ce qu'on y change (projets récents,
    disposition).
- **Si elle n'est plus là :** la relancer ainsi (PowerShell) :
  ```powershell
  $env:WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS='--remote-debugging-port=9222'; & D:\DEV\_build\absinthe\release\absinthe.exe D:\DEV\AbsintheIDE\crates\core
  ```
- **Commandes CDP :** `node scripts/test/cdp.mjs home <cmd>`. `home` désigne la fenêtre de projet.

  | Commande | Effet |
  |---|---|
  | `click X Y` / `rclick X Y` | Clic gauche ou droit, en px CSS |
  | `type "texte"` | Saisie |
  | `key <Key> <vk> [mods]` | Touche, avec 2 = Ctrl et 8 = Maj |
  | `shot D:/DEV/_build/scratch/out/tauri-X.png` | Capture |
  | `eval "(function(){ … })()"` | Exécute du JS |

  - **Utiliser `eval` pour mesurer** : `getBoundingClientRect` et `getComputedStyle`. C'est la façon fiable d'obtenir les tailles
    exactes.
  - **Dans les `eval` :** écrire `function(){}` et pas `=>`. Le `>` passé par le shell a créé des fichiers parasites. Deux
    fichiers vides ont déjà été commités par erreur, puis retirés dans `3f2f09b`.

### Côté GPUI

- **Capture :** `powershell -NoProfile -File scripts/test/gpui-parity/shot.ps1 -name gpui-X -clicks "x,y;r:x,y;m:x,y" [-after "texte"] [-keys "..."] [-folder none]`.
  - Le script lance `absinthe-gpui.exe` avec `ABSINTHE_DATA_DIR=D:\DEV\_build\scratch\data` sur `crates\core`, à la même
    taille que Tauri.
  - Il envoie des messages souris à **sa** fenêtre : `r:` pour le clic droit, `m:` pour un survol seul suivi de 900 ms
    d'attente (infobulles).
  - Il tape `-after`, capture, puis ferme l'app.
  - Il s'appuie sur `scripts/test/gpui-driver.ps1`.
- **Avant chaque capture GPUI**, `rm -rf /d/DEV/_build/scratch/data/gpui-layout` : sinon la disposition enregistrée de la
  capture précédente est restaurée.
- **Ouvrir `Cargo.toml` :** le clic `175,185` (dans l'explorateur) l'ouvre, comme dans l'état habituel de Tauri.

### Comparer

- **Écart de pixels :**
  ```
  python3 scripts/test/gpui-parity/cmp.py D:/DEV/_build/scratch/out/tauri-X.png D:/DEV/_build/scratch/out/gpui-X.png D:/DEV/_build/scratch/out/X [x y w h]
  ```
  - Le script empile Tauri, GPUI et la différence (×4) dans `X.png`, puis affiche le pourcentage de pixels différents.
  - La capture GPUI a 8 px de bordure invisible à gauche, que le script retire ; elle n'a pas de décalage vertical.
  - Toujours **regarder l'image** (outil Read), pas seulement le pourcentage.
- **Transitions de couleur :** `python3 scripts/test/gpui-parity/col.py x y0 y1 prefix` liste les changements de couleur le long
  d'une colonne dans `tauri-prefix.png` et `gpui-prefix.png`. C'est utile pour mesurer les hauteurs et les marges au pixel près.
- **Zoomer sur un détail :** recadrer avec PIL et agrandir ×3, puis lire l'image.
- **Cible :**
  - moins de 3 à 4 % de pixels différents par zone ;
  - le reste doit venir du lissage du texte : DirectWrite et Skia ne sont pas identiques, c'est accepté ;
  - même taille, même position, même couleur et même rayon à ±1 px.

## 4. Où en est la parité (commits de cette branche, du plus récent au plus ancien)

| Commit | Écran | Écart mesuré |
|---|---|---|
| `27b8823` | Panneau Dépendances (`DependenciesPanel.tsx`) : 360 px, sections par gestionnaire, filtres, recherche, « Vérifier les mises à jour » (réseau), menus ; chaque action tapée dans un terminal après confirmation (`TerminalPanel::open_typed`) | visuel vérifié |
| `2f1f9b9` | Panneau Git (`GitPanel.tsx`, `workbench/git_panel.rs`) : branche, Pull/Push/Stash, message et Commit (Ctrl+Entrée, Amend), listes et menus, Stash, Worktrees, bandeau d'état ; Ctrl+Maj+G | visuel vérifié |
| `ea8c8b9` | Panneau Sortie (`OutputPanel.tsx`, `output.rs`) : journal des serveurs suivi en direct | visuel vérifié |
| `be456cc` | Explorateur : créer, renommer en ligne, couleurs Git, ignorés, compteurs d'erreurs, clavier | |
| `8f9d9d8` `cddfac1` `7b641d4` | Accueil : Cloner, SSH (formulaire), Réglages en modale ; Paquet de diagnostic ; `ui::modal` | |
| `ab12068` … `ae7bb9d` | Réglages complets (tous les onglets) | 3,6 à 8,3 % selon l'onglet (données différentes) |
| `65148ff` | Panneau Problèmes (`ProblemsPanel.tsx`) : filtres par gravité avec nombres, champ Filtrer, groupes par fichier, menus clic droit (copier ; agent et correctifs grisés), pastilles d'erreurs et d'avertissements dans l'onglet | 2,8 % (zone du panneau) |
| `60096b8` | Panneau Rechercher (`SearchPanel.tsx`) : colonne de 298 px sans barre d'onglets, champs, Aa / ab\| / .*, Remplacer replié (inerte), interrupteur des fichiers ignorés, résultats virtualisés, marques, pastilles | 4,3 % vide ; 6,6 % avec résultats (texte) |
| `75d078b` | Terminal façon xterm (marges, ANSI du thème, curseur), groupe du bas à 244 px, barre d'état suivant le groupe actif, infobulles placées (`ui::Tipped`), raccourcis lus sur le clavier (Ctrl+² en AZERTY) | terminal 2,3 % |
| `54d7d0d` | Éditeur façon CodeMirror : chemin, gouttière, lignes de 21 px, ligne active, couleurs TOML ; badge de type et point « non enregistré » dans l'onglet ; barres de défilement fines | éditeur 3,9 % |
| `ca10a7f` `427b8a8` | Barre d'état : serveurs de langage, menu des problèmes, Ln/Col, indentation, encodage, fin de ligne, langage, menu du mode restreint, Pull et Push | égale, hors valeurs |
| `85aeb36` | Bandeau de confiance, Exécuter et Déboguer grisés en mode restreint, onglets au gabarit de dockview | 2,9 % |
| `8bfc130` | Accueil (`Home.tsx`) : marque, actions, projets récents en dossiers, carte de détection, fond à points errants | 3,2 % |
| `9d2a7e3` | Menu des branches (`BranchPicker.tsx`), opérations Git avec confirmation | |
| `733ee10` | Palette (`Palette.tsx`) : onglets, scripts, commandes, fichiers, projets, `:ligne`, menu d'actions | |
| `948ad5f` | Dialogues cscl-ui (confirmer, saisir, échec), corbeille de l'explorateur | |
| plus anciens | Ligne de titre en îlots et leurs menus, barre d'activités, îlots flottants, onglets de 36 px, menus contextuels d'onglet et d'explorateur | atelier complet 4,2 % |

## 5. Architecture de `crates/app` (binaire `absinthe-gpui`)

| Fichier | Rôle |
|---|---|
| `main.rs` | Polices (Sora, JetBrains Mono), thème `assets/themes/absinthe.json` (sombre et clair), assets : icônes Lucide avec un trait passé à 1,75, `brand/*.svg`, liaisons de touches |
| `shell.rs` | `Shell` (runtime tokio, fs, `store`, terminaux, confiance, LSP, événements) et `Project` : problèmes, serveurs, recherche, Git, détection |
| `windows.rs` | Ouverture de l'accueil et des fenêtres de projet |
| `workbench.rs` | Fenêtre de projet : `DockArea`, enregistrement des panneaux (`register_panel` pour la restauration, global `Restoring`), `add(...)`, `show_search`, `show_problems`, `toggle_*`, confiance, raccourcis. `BOTTOM_HEIGHT = 246` |
| `workbench/chrome.rs` | Ligne de titre (îlots, menus), barre d'activités, barre d'état |
| `workbench/group.rs` | Actions de groupe, `LastEditor` (onglet actif du groupe actif, utilisé par la barre d'état) |
| `workbench/tab_menu.rs` | Menu clic droit des onglets |
| `workbench/branches.rs` | Menu des branches |
| `ui/mod.rs` | Primitives cscl-ui : voir le détail sous le tableau |
| `ui/menu.rs` | Menus (`Entry::item(..).icon().shortcut().disabled()`, `Entry::Separator`, sous-menus), `menu::show(items, pos, end, window, cx)`, `menu::dropdown`, `menu::context`. Placement et animation repris de `Menu.js` (fondu et échelle 0,92) |
| `ui/dialog.rs` | `confirm`, `prompt`, `fail` (modales cscl-ui), `dialog::field` (TextField de 36 px) |
| `style.rs` | Jetons absents du thème gpui (`style::tokens(cx)` : surface_raised, accent_muted, accent_2, accent_2_muted, danger_muted, syntax_*…), `badge(label, color, width)` des types de fichier, `file_type(name…)` |
| `home.rs` | Accueil |
| `palette.rs` | Palette |
| `commands.rs` | Registre des commandes de la palette (beaucoup en `pending`) |
| `keymap.rs` | Port de `keymap.ts` : `keymap::label(id)` pour afficher, `physical_key(id)` |
| `explorer.rs` | Explorateur |
| `editor.rs` | Panneau éditeur, `status()` |
| `terminal.rs` | Terminal |
| `search_panel.rs` | Rechercher |
| `problems.rs` | Problèmes |
| `servers.rs`, `status.rs` | Serveurs de langage, statut |
| `welcome.rs` | Onglet Bienvenue |

`ui/mod.rs` regroupe les primitives cscl-ui :
- `icon(name, size)`, `icon_button(..)` ;
- `button(id, label, Variant::{Primary, Secondary, Ghost, Destructive, Warning}, small, cx)` ;
- `kbd`, `keys` ;
- `rule_h`, `rule_v` ;
- `badge_dot` ;
- les infobulles : `.tip(Side::{Top, Bottom, Right}, label, shortcut)` et `.tip_with(..)`, via le trait `Tipped`, placées comme
  `Tooltip.tsx`.

**Fork vendu de gpui-component** : `third_party/gpui-component`, branché par `[patch.crates-io]` (Apache-2.0). Les correctifs
Absinthe :

| Fichier | Correctif |
|---|---|
| `dock/tab_panel.rs` | Habillage dockview ; barre d'onglets masquée quand aucun panneau visible ne la veut (`Panel::title_bar` faux) |
| `dock/dock.rs`, `dock/mod.rs`, `dock/panel.rs` | `dirty()` (point « non enregistré »), tailles |
| `tab/tab.rs`, `tab/tab_bar.rs` | Onglets de 36 px |
| `input/input.rs` | Marges de 4 px de l'éditeur de code |
| `input/gutter_style.rs` | `with_line_number_leading` |
| `highlighter/absinthe/toml.scm`, `highlighter/languages.rs` | TOML comme le mode legacy de CodeMirror |
| `theme/mod.rs` | Barres de défilement de 6 px, rayon 3, retrait de 2 px |
| `tooltip.rs` | Infobulles |

`gpui-kit` et `gpui-base` 0.13 viennent du registre (non vendus), dans `~/.cargo/registry/src/*/gpui-kit-0.13.0` et
`gpui-base-0.13.0`.

## 6. Pièges GPUI déjà rencontrés

- `KeyBinding::new` veut un `&'static str` : `.leak()` pour la seule liaison dynamique (Ctrl+²).
- Les en-têtes de groupe se dessinent après le workbench : appeler `window.refresh()` quand l'onglet actif change (`group.rs`).
- `gpui_kit::base::scrollbar` est privé : passer par `gpui_kit::component::scroll::{Scrollbar, ScrollbarMode}`. Le mode
  « toujours visible » se règle dans le code (`main.rs`), la clé du JSON de thème n'est pas lue.
- Glyphes absents de JetBrains Mono (⚙) : GPUI bascule sur une police emoji trop grande. `style::badge` utilise
  « Segoe UI Symbol » pour les caractères non ASCII.
- Les raccourcis s'affichent par code de balayage (`MapVirtualKeyW`), pas par VK, sinon on obtient « Ctrl+Ù » au lieu de
  « Ctrl+² ».
- La barre de défilement native de WebView2 prend environ 10 px de largeur quand une liste déborde, alors que celle de GPUI
  recouvre le contenu. Réserver la place, comme dans `search_panel.rs` (`overflows`).
- `rounded-md` de cscl-ui = **8 px** (`--radius-md`), `rounded-[6px]` = 6, `radius-lg` = 14. Mesurer au besoin avec
  `getComputedStyle`.
- Texte : `letter-spacing` (`tracking-[0.06em]` des titres en capitales) n'est pas reproduit ; écart accepté jusqu'ici.
- `tr!` renvoie `&'static str` sans argument, `String` avec arguments.
- Lire le `Workbench` dans le `new` d'un panneau qu'il crée (ou qu'une disposition restaure) panique (« already being
  updated ») : différer avec `cx.defer` (voir `git_panel.rs`, `deps_panel.rs`).
- `Textarea` / `Input` : la taille du texte vient de `Size` (`text_sm`) et la hauteur de ligne est fixée à 1,25 rem ;
  surcharger avec `.text_size(..)` et `.line_height(..)` sur l'élément lui-même.
- Pluriels : `absinthe_i18n::trn!("k_one", "k_other", n)` (français : 0 est « one »), jamais `n == 1`.
- Les panneaux latéraux qui ont besoin du workbench (Git, Dépendances) sont des sous-modules de `workbench` et tiennent un
  `WeakEntity<Workbench>` ; `Restoring.workbench` le donne aux constructeurs de la disposition restaurée.
- `shot.ps1` : les clics sont en pixels client, environ 8 px de moins que sur la capture.
- Les placeholders des `InputState` sont fixés à leur création : un changement de langue à chaud ne les met pas à jour
  (à noter en `shortcut:` le jour où la langue change à chaud).

## 7. Travail en cours : panneau Docker (écrit, ni branché ni compilé, non commité)

`crates/app/src/workbench/docker_panel.rs` (non suivi par Git) porte `DockerPanel.tsx` et le backend de
`src-tauri/src/docker.rs` :
- détection, `Watcher` gardé par le panneau, abonnement au `watch::Receiver` ;
- journaux (`Follower` lu toutes les 50 ms, 5000 lignes au plus) et stats toutes les 2 s ;
- onglets, groupes Compose avec les services manquants, menus de conteneur et de groupe ;
- Compose avec approbation (`compose-approved`, même clé que Tauri), `exec`, `pull` et installation tapés dans un
  terminal (`typed_terminal`) ;
- « Démarrer Docker Desktop » ;
- un test.

Pour finir :
1. Branchement. Dans `workbench.rs` :
   - `mod docker_panel;` ;
   - `DockerSlot`, `Restoring.docker` et `register_panel(cx, "docker", …)`, sur le modèle de « dependencies » ;
   - `show_docker`, `docker_shown` et `toggle_docker`, dans le dock **droit** (`DockPlacement::Right`) à **360 px**.
     Tauri le place dans la colonne de droite (`ui/src/dock/sync.ts`), sans barre d'onglets ;
   - la liaison Ctrl+Maj+O (`keymap.rs` a déjà `dockerPanel`).
2. Dans `chrome.rs`, le bouton `act-docker` bascule le panneau. Dans `commands.rs`, `shortcut.dockerPanel` y mène.
3. Dans `crates/app/Cargo.toml`, ajouter `absinthe-docker = { path = "../docker" }` (et `serde_json` s'il manque).
4. Ajouter la clé `rs.app.docker.n_containers` (« {count} container(s) » / « {count} conteneur(s) ») dans **les deux**
   locales. Tauri écrit ce texte en dur.
5. Compiler. Points à surveiller :
   - la signature de `engine_call` (closure `AsyncFnOnce` envoyée au runtime ; au besoin, la remplacer par une
     fonction qui prend un `Box<dyn FnOnce(Engine) -> BoxFuture>`) ;
   - le `Default` de `DockerSnapshot` (`unwrap_or_default`) ;
   - `.font_family(".SystemUIFont")` en double dans la note des journaux (garder `Sora`).
6. Lancer `cargo test -p absinthe-app names_with_shell_syntax` et `cargo test -p absinthe-i18n`.
7. Vérifier contre Tauri. Docker Desktop est installé mais **arrêté** sur cette machine : comparer l'état « Docker n'est
   pas démarré ». Ne pas lancer Docker Desktop sans l'accord de l'auteur.
8. Commiter.

Raccourcis assumés, notés en `shortcut:` dans le fichier :
- pas de choix de « Machine » (hôte SSH) ;
- la case « Supprimer aussi ses volumes anonymes » devient le second bouton du dialogue ;
- l'inspection est affichée en texte brut ;
- les codes ANSI sont retirés.

Ensuite : SSH, bases de données, débogage, historique et diff, agents, routes Next.js, Cargo, extensions.

## 8. Reste à faire (ordre conseillé)

1. **Panneaux de l'étape 3 restants**, avec leur fonction (`docs/migration-gpui.md`) : Docker, SSH, bases de données,
   débogage, historique et diff (le diff débloque « Ouvrir le diff » de Git et « Comparer » des branches et des stash),
   agents, routes Next.js, Cargo, extensions. Les entrées de la barre d'activités et de la palette existent (inertes).
2. Sortie : les sorties Git, Agents et Absinthe sont vides (rien n'est capté dans l'app GPUI).
3. Git : bandeau d'échec typé (« Publier la branche », « Pull puis push »…), annulation d'une écriture, Remotes…,
   installation de MinGit, Git absent ou trop ancien distingués.
4. **Thème clair :** tout recomparer en clair. Les jetons sont dans `absinthe.json` et `style.rs`, mais rien n'a été vérifié en
   clair.
5. **Animations :**
   - Déjà faites : ouverture des menus (fondu et échelle 0,92), points de l'accueil, rotation du serveur, délai des
     infobulles.
   - Manquent : transitions de survol (environ 150 ms dans Tauri), fondu des dialogues et de la palette, glissement des
     panneaux, interrupteur (200 ms).
6. **Petits écarts connus :**
   - flèches des barres de défilement Windows ;
   - piste horizontale de l'éditeur qui commence après la gouttière ;
   - mise en évidence des crochets appariés ;
   - libellé d'outil des scripts dans la palette (`toolOf`) ;
   - éléments de la barre d'état pour tâche, env, agents et SSH : Tauri ne les montre que s'ils sont actifs.
7. **Mettre à jour `docs/migration-gpui.md`** (section « Parité visuelle », avancement) et la mémoire du projet.

## 9. À signaler à l'auteur au rapport final (ce qu'il doit regarder)

- **Fork de gpui-component :** `third_party/gpui-component` (5,6 Mo, Apache-2.0) et ses correctifs (section 5). Il faut
  décider si on le garde dans le dépôt.
- **Ses données dans l'instance Tauri de référence :** elle utilise son vrai dossier de données. Pendant les tests, `crates\core`
  a été ouvert et un projet de test non approuvé a été ouvert puis retiré de ses projets récents. Sa disposition a pu changer.
- **Entrées inertes :** les entrées marquées `shortcut:` (39) sont visibles mais inertes ou grisées tant que leur fonction n'est
  pas portée.
- **Flou d'arrière-plan :** absent, GPUI n'a pas de flou d'arrière-plan.
- **Erreurs de commit :** l'amend de `13b8cbd` (non poussé) et le commit `3f2f09b`, qui retire deux fichiers parasites.
- **Liaison de touche :** la liaison Ctrl+² est une chaîne `.leak()` (fuite unique, voulue).
- **Groupe actif après restauration :** dans une disposition restaurée, le dernier groupe dessiné devient le groupe actif.
- **Infobulles :** une infobulle GPUI peut rester affichée si on clique juste après le survol. C'est une limite de GPUI.
- **Corrections propres à GPUI :** ligne Journal, cases à cocher stylées, largeurs des modales (640 pour le Paquet de
  diagnostic, 520 pour Cloner et SSH, au lieu des 384 px que `max-w-sm` impose dans Tauri), boutons du Paquet de
  diagnostic que Tauri coupe.
- **Non testé de bout en bout :** le clonage par le réseau, un commit et un push depuis le panneau Git (seule l'indexation
  l'a été), une action de dépendance confirmée.
- **Données lues dans le dossier de données :** `mcp.toml`, `agents.toml`, `keybindings.json` de l'utilisateur.
- **Absents de l'app GPUI :** le programme de mise à jour et les journaux (« Absinthe est à jour » et la sortie Absinthe
  sont des `shortcut:`).
