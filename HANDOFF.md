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
- Les placeholders des `InputState` sont fixés à leur création : un changement de langue à chaud ne les met pas à jour
  (à noter en `shortcut:` le jour où la langue change à chaud).

## 7. Travail en cours : « Réglages » (rien n'est écrit dans le code)

**Ce que fait Tauri :**
- `ui/src/settings/SettingsPanel.tsx` est un panneau du dock, ouvert au centre comme un éditeur :
  - un par fenêtre (`PanelKind::Settings`) ;
  - onglet avec l'icône `Settings2` et le titre « Réglages » ;
  - ouvert par Ctrl+, ou par le bouton du bas de la barre d'activités (`act-settings` dans `chrome.rs`, aujourd'hui inerte) ;
  - ouvert aussi par les commandes `shortcut.settings`, `settings.keys`, `settings.security`, `settings.updates` et
    `shortcut.pluginsPanel` de `commands.rs`, qui choisissent l'onglet (`askSettingsTab`).
- Sur l'accueil, « Réglages » ouvre les mêmes onglets (`SettingsTabs`) dans une modale (`Home.tsx`), sans l'onglet « Agents ».
  Voir `home.rs:643`, aujourd'hui inerte.

**Mesures prises sur Tauri** (fenêtre de 1280 px, panneau central x = 371 → 1268) :
- **Contenu :** `max-w-2xl` (672 px) centré, `px-8` dès que le conteneur fait au moins 560 px (sinon `px-4`), `py-6`.
  - Le h1 « Réglages » : 18 px, semi-gras, `pb-3`, boîte de 40 px de haut.
  - Le contenu commence à x = 478 et y = 95.
- **Onglets (`Tabs.js` de cscl) :**
  - liste avec bordure basse et écart de 4 px, `mb-5` ;
  - onglet de 40 px de haut, `px-3`, 14 px de taille, moyen ;
  - onglet actif : souligné de 2 px en accent, texte normal ; inactif : texte atténué ;
  - défilement horizontal si l'espace manque (dans la capture, « Mises à jour » est coupé à droite).
  - Ordre : Général, Raccourcis, Modules, Plugins, Agents, MCP, Sécurité, Mises à jour. Les clés sont `settingsPanel.general`,
    `.shortcuts`, `.security` et `.updates` ; « Modules », « Plugins », « Agents » et « MCP » sont écrits en dur dans le TSX.
- **Titres de section h2 :** 11 px, moyen, capitales, `tracking 0.66px`, atténué, `pb-1`, et `pt-6` sauf le premier.
- **Lignes `Row` :**
  - `flex-wrap`, `items-center`, écart horizontal de 24 px et vertical de 8 px, `py-3` ;
  - colonne du libellé : `min-w 220`, `flex-1`, écart de 2 px ; libellé en 13 px, indice en 12 px atténué ;
  - séparateur `divide-y` (bordure en haut, sauf la première ligne).
- **`Segmented` (`ui/src/lib/Segmented.tsx`) :**
  - bordure, surface surélevée, rayon 8, marge intérieure de 3 px, écart de 4 px ;
  - options de 24 px, `px-2.5`, 12 px moyen, rayon 8 ;
  - option active : fond de survol, texte normal ; les autres : texte atténué, survol.
  - Mesure : groupe de 224×32 à (894, 252), première option de 73×24.
- **`Switch` :**
  - 44×24, rond, accent quand activé, sinon fond de survol ;
  - bouton de 20 px blanc avec ombre, décalé de 2 px, glissé de 20 px.
  - Il existe déjà inline dans `search_panel.rs` : **l'extraire dans `ui/mod.rs`** (`ui::switch(id, on, cx)`) et l'utiliser aux
    deux endroits.
- **`TextField` :** `ui::dialog::field` (36 px, rayon 8, bordure accent au focus), `mono` pour le chemin de git, largeurs
  `w-72` et `w-24`, suffixe « min ».
- **`Button` :** `ui::button(.., Variant::Secondary, small=true, cx)`.

**Contenu de « Général » (`SettingsForm.tsx`), sections dans l'ordre :**

1. **APPARENCE.**
   - Langue / Language : Système, English, Français.
   - Thème : Sombre, Clair, Système, avec un indice.
   - Taille de l'interface : ×0,5 à ×2, avec une virgule décimale en français.
2. **ÉDITEUR.**
   - `ImportExport` : cases à cocher pour Réglages, Raccourcis, Langages, Agents, Serveurs MCP, Dispositions de projet, Liste
     des plugins, plus les boutons Exporter, Importer et Annuler l'import.
   - Journal : un `Segmented` Erreurs / Avertissements / Infos / Débogage, plus les boutons « Ouvrir le dossier » et « Archive
     de diagnostic ».
   - Indications dans le code : interrupteur.
   - Vérifier avec Clippy : interrupteur.
3. **FORMATER À L'ENREGISTREMENT.** Rust, TypeScript et JavaScript, CSS et SCSS, HTML, JSON, TOML, Slint. L'indice dépend du
   langage : « Prettier du projet… » pour TypeScript, CSS, HTML et JSON, « le serveur de langage… » pour les autres, avec le
   raccourci de `format`.
4. **GIT.**
   - Chemin de git : champ, avec un indice « trouvé : git x.y (source) : programme », via `absinthe_git::locate::find_git`.
   - Récupérer automatiquement : minutes de 0 à 1440.
   - Toujours --force-with-lease : interrupteur.
5. **TERMINAL.**
   - Shell : `absinthe_core::terminal::launch::shells()`.
   - Intégration du shell : interrupteur.
   - Suggestions : interrupteur.
6. **ANCIENNES DONNÉES.** Seulement si `absinthe_core::migrate::legacy(data_dir)` renvoie quelque chose : bouton Supprimer
   avec confirmation.

**Écrire les réglages :**
- `shell.store.load_settings()` et `save_settings(&s)` (`crates/core/src/settings.rs`).
- Ajouter dans `shell.rs` une méthode `Shell::set_settings(|s| …)` qui charge, modifie et enregistre, puis applique comme
  `src-tauri/src/settings.rs::set_settings` :
  - **Langue :** `absinthe_i18n::set_language`, puis `cx.refresh_windows()`.
  - **Thème :** sortir l'application du thème de `design()` dans `main.rs` vers une fonction appelable, puis rafraîchir.
  - **Clippy :** `lsp.set_settings("rust-analyzer", json!({"rust-analyzer":{"check":{"command": "clippy"|"check"}}}))`.
  - **Git :** rouvrir le statut Git.
- **Import et export :** passer par `absinthe_core::settings_io::{export, preview, apply, undo}` avec
  `Sources { data, config }`, comme dans `src-tauri/src/settings.rs`. Pour choisir le fichier, utiliser
  `cx.prompt_for_new_path` et `cx.prompt_for_paths` de GPUI.
- **Taille de l'interface :** GPUI n'a pas de zoom global simple, car les tailles sont en px. La laisser affichée et l'enregistrer,
  avec `shortcut:`.
- **« Archive de diagnostic » :** c'est la modale `DiagnosticsDialog.tsx`, à porter ensuite.

**Onglets suivants, à porter un par un, chacun avec sa capture comparée :**
- `KeybindingsPanel.tsx` (115 lignes) ;
- `ModulesPanel.tsx` (137) ;
- `PluginsPanel.tsx` (203) ;
- `AgentsSettings.tsx` (119) ;
- `McpSettings.tsx` (144) ;
- `SecurityPanel.tsx` (52, les dossiers de confiance) ;
- `UpdatesPanel.tsx` (105) ;
- `DiagnosticsDialog.tsx` (59).

**Comparer :** dans Tauri, `node scripts/test/cdp.mjs home click 36 663` ouvre les Réglages (bouton du bas de la barre
d'activités, à y = 663 pour 720 px de haut). La capture de référence est déjà prise : `D:/DEV/_build/scratch/out/tauri-settings.png`.
**Attention :** dans cette capture, Tauri a encore le panneau Rechercher et le groupe du bas (Problèmes) ouverts. Fermer
d'abord le groupe du bas et ouvrir l'explorateur, ou comparer seulement la zone du panneau central.

## 8. Reste à faire (ordre conseillé)

1. **Réglages complets**, panneau et modale de l'accueil (section 7).
2. **Accueil :**
   - modale « Cloner un dépôt » (`ui/src/workbench/CloneDialog*.tsx` ou équivalent : `grep -rn "Clone" ui/src --include=*.tsx`) ;
   - modale SSH ;
   - bouton Réglages (modale).
3. **Explorateur :**
   - renommer et créer en ligne (champ dans l'arbre) ;
   - couleurs Git des fichiers (`style::tokens().git_*` existe, non utilisé) ;
   - compteurs d'erreurs par dossier (`errorCounts` de `ui/src/lsp/problems.ts`).
4. **Notifications et toasts** (cscl-ui `feedback/`), **sortie des serveurs de langage** (`view.output`).
5. **Panneaux de l'étape 3**, à créer avec leur fonction (`docs/migration-gpui.md`) :
   - Git (`ui/src/git/`) ;
   - débogage ;
   - agents ;
   - bases de données ;
   - Docker ;
   - SSH ;
   - dépendances ;
   - routes Next.js ;
   - Cargo ;
   - historique ;
   - extensions.

   Les entrées de la barre d'activités et de la palette existent déjà (inertes).
6. **Thème clair :** tout recomparer en clair. Les jetons sont dans `absinthe.json` et `style.rs`, mais rien n'a été vérifié en
   clair.
7. **Animations :**
   - Déjà faites : ouverture des menus (fondu et échelle 0,92), points de l'accueil, rotation du serveur, délai des
     infobulles.
   - Manquent : transitions de survol (environ 150 ms dans Tauri), fondu des dialogues et de la palette, glissement des
     panneaux, interrupteur (200 ms).
8. **Petits écarts connus :**
   - flèches des barres de défilement Windows ;
   - piste horizontale de l'éditeur qui commence après la gouttière ;
   - mise en évidence des crochets appariés ;
   - libellé d'outil des scripts dans la palette (`toolOf`) ;
   - éléments de la barre d'état pour tâche, env, agents et SSH : Tauri ne les montre que s'ils sont actifs.
9. **Mettre à jour `docs/migration-gpui.md`** (section « Parité visuelle », avancement) et la mémoire du projet.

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
