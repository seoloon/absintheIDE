# Jet 01 — Interface et identité de marque

Date : 2026-12-02 · Canvas source : https://claude.ai/artifact/NegGynQeXog335XBCf5mXq (pages « Interface » et « Identité de marque »)
Références : `docs/cahier-des-charges.md`, cscl-ui v2.1.0.

> Écrit pour l'interface web d'origine. Les maquettes, mesures, couleurs et textes font toujours foi ; les composants nommés
> ici (cscl-ui, dockview, CodeMirror, xterm.js) ont été redessinés avec GPUI (ADR 0012) : voir `crates/app/src/ui` et
> `crates/app/src/style.rs`.

Ce dossier est la référence visuelle d'AbsintheIDE pour Claude Code. Toutes les maquettes sont en anglais, la langue de l'interface. Il décrit **à quoi l'interface doit ressembler**, pas comment elle est codée : les maquettes sont statiques et leur contenu (fichiers, commits, sessions, chiffres) est fictif.

## Comment s'en servir

| Besoin | Fichier |
|---|---|
| Voir un écran | `screens/<Écran>.png` (2×). Lire l'image avant d'implémenter. |
| Valeur exacte (espacement, taille, couleur) | `screens/<Écran>.html` : ouvrir dans un navigateur ou lire le source. `<Écran>.light.html` = thème clair. |
| Couleurs, polices, syntaxe | `tokens/absinthe-theme.css` (à copier dans `ui/src/`), `tokens/tokens.json` |
| Logo, icônes d'app, favicon | `assets/logo/*.svg`, `assets/app-icon/*` |
| Règles de marque | `brand/*.png` et le résumé plus bas |
| Modifier la maquette ou créer le jet suivant | `source/` (fichiers du canvas et générateurs) |

## Règles d'implémentation

1. **Composants cscl-ui d'abord.** Chaque zone ci-dessous nomme le composant cscl-ui à utiliser. Les classes CSS des maquettes (`.ab`, `.panel`, `.row`, `.tab`, `.btn`…) sont propres aux maquettes : ne pas les recopier, utiliser les composants et les utilitaires Tailwind de cscl-ui (`bg-surface`, `text-text-muted`, `border-border`, `rounded-lg`, `shadow-float`…).
2. **Aucune couleur en dur.** Tout passe par les jetons cscl-ui plus `tokens/absinthe-theme.css`. Le thème clair est le même écran avec `data-theme="light"` sur `<html>`.
3. **Cahier §15 : pas d'interface décorative.** Les maquettes montrent l'IDE complet (phases 1 à 5). N'afficher un élément que si sa fonction existe dans la phase en cours ; sinon le masquer, ou le marquer « Expérimental ». Voir la colonne « Phase » plus bas.
4. **Panneaux = dockview** thémé avec les variables cscl-ui (`ui/src/workbench/dockview-theme.css`). Les panneaux flottent sur le fond noir : rayon `--radius-lg` (14 px), bordure `--color-border`, écart de 8 px entre panneaux, marge de fenêtre de 12 px.
5. **Éditeur CodeMirror et terminal xterm.js** : leurs thèmes se dérivent des variables `--absinthe-syntax-*` et des jetons cscl-ui, en clair et en sombre (spec §5.7).
6. **Densité** : deux réglages, confortable (lignes de liste 26 px, ligne de code 21 px) et compacte (22 / 19 px).
7. **Textes** : l'interface est en anglais. Phrases courtes, on s'adresse à l'utilisateur avec *you*, les boutons nomment l'action (« Allow once », jamais « OK »), pas de point d'exclamation ni d'emoji, petits libellés en capitales. Prévoir l'i18n dès le départ (aucune chaîne en dur dans les composants). Les chaînes fixes des composants cscl-ui passent par leur prop `labels`.
8. **Icônes** : `lucide-react`, trait 1,75 ; 14 px dans les listes, 16 px dans les boutons.

## Écrans

### Workbench — `screens/Main.png`
Phase 1 (disposition, éditeur, terminal) ; diagnostics en phase 2, statut Git en phase 3, panneau agent en phase 4.

| Zone | Contenu | cscl-ui / brique |
|---|---|---|
| Barre de titre | Signe, sélecteur de projet, branche, configuration d'exécution (lancer, déboguer, arrêter), champ de recherche ⌘K, disposition, nombre de fenêtres, contrôles de fenêtre | `TitleBar` / `WindowControls` (`/tauri`), `DropdownMenu`, `IconButton`, `Kbd` |
| Barre d'activités (48 px) | Fichiers, recherche, Git (badge), exécution, agents (badge attention), BDD, Docker, SSH ; en bas plugins et réglages | `IconButton` + `Tooltip`, état actif = `accent-muted` / `accent` |
| Explorateur (256 px) | Arborescence avec statut Git (M en `accent-2`, A en `accent`, erreurs en `danger`), bloc « Projet détecté » | `TreeView`, `Chip` |
| Groupe d'éditeurs | Onglets (point = non enregistré, badge « Agent »), diviser, détacher dans une fenêtre, fil d'Ariane jusqu'au symbole, gouttière Git, indications de type, soulignés d'erreur, carte de diagnostic et correctifs | dockview + `TabBar`, `Breadcrumbs`, CodeMirror, `Menu` pour les correctifs |
| Panneau bas (248 px) | Terminaux, tâche `tauri dev`, Problèmes (badges), Cargo, Sortie | xterm.js, `Badge` |
| Panneau agent (360 px) | Onglets de sessions, worktree, conversation, carte de modifications (+/−, extrait de diff, Reject / View diff / Accept), demande de permission (couleur attention), champ de saisie avec contexte | `CommentCard`-like, `Button` (`primary`, `secondary`, `ghost`, `warning`), `Chip` |
| Barre d'état | Branche, ↑↓, erreurs et avertissements, rust-analyzer, serveur de dev, position, encodage, langage, écran et fenêtre, mémoire | boutons `ghost` 24 px |

### Command Palette — `screens/Palette.png`
Phase 3. Résultats groupés : scripts, commandes (avec raccourci), fichiers, agents, environnements ; filtres par catégorie ; préfixes `>` `@` `#` `:` en pied. → `CommandPalette`, `Kbd`, `Badge`.

### Git — `screens/Git.png`
Phase 3. Colonne gauche : branche, Pull / Push / Stash, message de commit, « Commit » et « Commit and push », listes Staged / Changes / Stash / Worktrees. Centre : diff côte à côte ou unifié, navigation entre changements, actions par bloc (dont l'origine « proposé par un agent »). Droite : historique en graphe de branches et pull request. → `TextArea`, `Button`, `SegmentedControl`, `ListRow`, `Badge`.

### Agents — `screens/Agents.png`
Phase 4. Sessions regroupées par projet avec statut (Permission, Running, Done, Error), agents détectés et mises à jour ; conversation avec étapes d'outils, plan à cocher, liste des modifications ; réglages de session : mode de permission (Ask / Edits / Plan only), accès au projet, règles Always / Ask / Never, serveurs MCP. → `SegmentedControl`, `Switch`, `Badge`, `InlineBanner` pour la permission.

### Bases de données et Docker — `screens/Data.png`
Phase 5. Connexions (Postgres via Docker, Redis, SQLite, distante en lecture seule via SSH), « Create a test database », éditeur SQL avec connexion active, résultats, conteneurs Docker groupés par Compose, logs. → `TreeView`, `Table`, `LogConsole`, `Button`.

### Accueil — `screens/Welcome.png`
Phase 1 (projets récents, ouvrir dans cette fenêtre ou une nouvelle) et phase 3 (détection du projet et propositions à cocher, « Nothing in the project changes without your approval »). Fond : motif de perforations. → `ListRow`, `Checkbox`, `SegmentedControl`, `Backdrop` (ou le motif de la marque).

## Identité de marque — `brand/`

- **Nom** : Absinthe (le dépôt reste AbsintheIDE). Logotype en minuscules : « absinthe ».
- **Signe** : la cuillère à absinthe vue de dessus ; trois fentes inclinées à 14° (`///`, les commentaires de doc Rust), une goutte Fairy Green, coupure en haut à droite inclinée à 14°, dans l'axe des fentes. Grille 64, trait 4. Version pleine (`mark-solid.svg`) sous 24 px.
- **Logotype** : Sora Semibold, interlettrage −0,035 em ; le point du i est la goutte. `assets/logo/wordmark*.svg` sont vectorisés (aucune police requise).
- **Couleurs** : Fairy Green `#b4e061`, Louche `#e3f1cf`, Bottle `#1e2e10`, Sugar `#f5f3ea`, Counter `#000`, Brass `#c9a54e` (illustration seulement).
- **Polices** : Sora (interface), JetBrains Mono (code), Instrument Serif italique (accroches marketing seulement).
- **Accroche** : « Code, distilled. »
- **À éviter** : rotation, autre couleur de goutte, halo ou ombre, déformation.
- **Clin d'œil autorisé** : vocabulaire du rituel dans les chargements (« Distilling the index… »), jamais dans une erreur.

## Assets

| Fichier | Usage |
|---|---|
| `assets/app-icon/app-icon-1024.png` | Source des icônes de l'application (`crates/app/assets/brand/icon.ico` et `.icns`) |
| `assets/app-icon/app-icon.svg`, `app-icon-light.svg` | Icône vectorielle sombre / claire |
| `assets/app-icon/app-icon-small.svg`, `favicon.svg` | Petites tailles (version pleine) |
| `assets/logo/mark-currentcolor.svg` | Signe en `currentColor` avec goutte `var(--color-accent)`, à intégrer dans l'UI (barre de titre, accueil) |
| `assets/logo/lockup-*.svg`, `wordmark*.svg`, `mark*.svg` | Logo complet, logotype, signe ; variantes pour fond clair et monochromes |

## Limites connues

- Maquettes en largeur desktop (1440 × 900) ; le comportement aux petites fenêtres reste à définir dans dockview (repli des panneaux latéraux).
- Les écrans en thème clair sont générés en échangeant les jetons ; ils n'ont pas été retravaillés à la main.
- La carte de diagnostic et la demande de permission sont montrées ouvertes pour la lisibilité ; dans l'app ce sont des états transitoires.
