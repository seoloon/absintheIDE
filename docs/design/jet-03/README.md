# Jet 03 — Accueil

Date : 2026-12-28 · Canvas source : https://claude.ai/artifact/NegGynQeXog335XBCf5mXq (page « Home »)
Remplace l'écran `Welcome` du [jet 01](../jet-01/README.md) et l'accueil actuel de `crates/app/src/home.rs`.

## Comment s'en servir

1. Regarder `screens/home.png`, puis les autres états.
2. Ouvrir `screens/home.html` dans un navigateur : l'écran y est **manipulable** (recherche, flèches, Entrée, clic, Ctrl+clic, clic droit, glisser d'un dossier à l'autre). Il charge les polices de `crates/app/assets/fonts`. États par l'adresse : `?query=web`, `?theme=Light`, `?firstRun=true`, `?picked=flick,vps`.
3. Lire les valeurs exactes dans le CSS de ce fichier (classes `h-*`). Le script de bas de page ne sert qu'à la maquette : ne pas le porter.

Les projets, commits et chiffres affichés sont des exemples.

| Image | État |
|---|---|
| `home.png` | Repos : le dernier projet ouvert est en surbrillance |
| `home-hover.png` | Pointeur posé sur une ligne |
| `home-menu.png` | Clic droit ou « … » |
| `home-search.png` | Recherche « web » |
| `home-clone.png` | URL Git collée |
| `home-select.png` | Plusieurs projets sélectionnés |
| `home-first-run.png` | Aucun projet |
| `home-light.png` | Thème clair |
| `home-narrow.png` | Fenêtre de 860 px |

## Ce qui change, et pourquoi

| Avant | Maintenant |
|---|---|
| Sélectionner, puis « Ouvrir le projet » en bas à droite | **Un clic ouvre.** Entrée aussi |
| Une liste de lignes de 54 px, 9 projets visibles | Une colonne par dossier, lignes de 32 px, 34 projets visibles en 1280 × 720 |
| Case à cocher sur chaque ligne | Ctrl+clic ; la coche remplace l'icône des seuls projets sélectionnés |
| « propre », la stack et la date partout | Une ligne ne montre que l'inhabituel |
| Panneau de droite : scripts en texte, « Services — » | Panneau du haut : scripts à lancer, état Git, activité |
| La recherche retire les autres projets | Ils s'estompent, à leur place |

## Règles de comportement

**Ordre.** Dans un dossier, les projets sont triés **par nom**, jamais par date : chacun garde sa place. La récence se lit à la couleur du nom : texte normal si ouvert depuis moins de 7 jours, atténué au-delà. Dossiers par nom, « No folder » en dernier.

**Surbrillance** (`selected`). Au départ, le dernier projet ouvert. Elle suit les flèches tout de suite, et le pointeur **après 180 ms de repos** : en remontant vers le panneau du haut, traverser des lignes ne change donc rien. Le panneau du haut décrit toujours le projet en surbrillance.

**Ouvrir.** Clic ou Entrée : cette fenêtre. Ctrl+Entrée, Maj+clic ou « New window » : une nouvelle. Le choix « Cette fenêtre / Nouvelle fenêtre » disparaît. Si le projet a déjà une fenêtre (`windows_of`), le bouton devient « Go to window » et l'active.

**Clavier.** Le champ garde le focus. ↑ ↓ dans la colonne, ← → d'une colonne à l'autre au même rang (seulement si le champ est vide, sinon elles déplacent le curseur). Pendant une recherche, ↑ ↓ parcourent les résultats en boucle. Échap : ferme le menu, puis vide la sélection, puis vide le champ. Suppr, champ vide : retire de la liste, avec la confirmation actuelle pour plusieurs. Ctrl+O et Ctrl+, inchangés.

**Un seul champ.** Selon le texte saisi, le panneau du haut change et Entrée fait ce que dit son bouton :

| Saisie | Panneau | Entrée |
|---|---|---|
| `https://…`, `git@…`, `git://…` | « Clone {nom} », dossier d'arrivée | `CloneDialog` prérempli, puis ouverture |
| `C:\…`, `~`, `/…`, `\\…` | « Open {nom} » | Ouvre ce dossier |
| `ssh://…`, `ssh {hôte}` | « Connect to {hôte} » | `SshDialog` prérempli |
| Autre, avec résultat | Le meilleur projet | L'ouvre |
| Autre, sans résultat | « No project named “…” » | « Open a folder… » |

Classement : début du nom, puis contenu dans le nom, puis lettres dans l'ordre (`cweb` trouve `core-website`), puis branche, dossier, stack.

**Une ligne**, de gauche à droite : icône, nom, branche si ce n'est ni `main` ni `master`, puis à droite, en `accent_2` et seulement s'ils existent : travail d'agent à relire (`sparkles`), fichiers modifiés (point), commits à pousser (`arrow-up`), à tirer (`arrow-down`). Au survol, « … » remplace ces marques. Le chemin est dans l'infobulle.

**Icône** : celle du projet (`project_icon`), sinon celle de sa technologie principale. La maquette écrit `rs`, `tsx`… ; dans l'app, utiliser les icônes Tabler de l'explorateur (`style::badge` et les teintes de `file_type`).

**« Next up »** : 4 lignes. D'abord ce qui attend l'utilisateur (permission d'un agent, fichiers d'agent à relire, commits à tirer), puis les derniers projets ouverts autres que celui en surbrillance au départ. Jamais vide.

**Activité** : 28 fentes `///`, une par jour, la dernière pour aujourd'hui. Teintes par nombre de commits (0, 1, 2–3, 4 et plus), aujourd'hui en accent.

**Glisser** une ligne sur une autre colonne la range dans ce dossier (`Home::file`) ; si elle fait partie de la sélection, toute la sélection suit. La colonne visée prend une bordure accent.

**Sélection** : la barre du bas remplace les aides clavier. Tant qu'elle est ouverte, un clic simple coche ou décoche. Maj+clic garde la sélection d'une plage dans ce cas.

## Mesures (fenêtre 1280 × 720)

| Élément | Valeur |
|---|---|
| Marges de la fenêtre / espace entre panneaux | 12 px sur les côtés, 10 px en haut / 8 px |
| Barre de titre | îlots de 40 px, rayon 12 ; la recherche prend la place restante |
| Grille | 4 colonnes égales ; 250 px au minimum, au-delà la grille défile |
| Panneau du haut | 3 colonnes × 158 px, marges 18 / 20 / 16 ; « Next up » : 1 colonne |
| Panneau de dossier | rayon 14, marges 4 / 5 / 5, en-tête 30 px, hauteur selon son contenu |
| Ligne | 32 px (30 et la bordure), rayon 9, icône dans 28 px |
| Fentes | 28 × (4 × 62 px), inclinées de 14°, sur 246 px |
| Boutons | 32 px, rayon 9 ; barre du bas 26 px, rayon 7 |
| Pied | 32 px, fond opaque |
| Texte | Sora 21/600 (titre), 13/500 (noms), 12,5 (boutons, état), 11,5 (secondaire) ; interligne 18 px |
| Ligne en surbrillance | fond `accent_muted`, bordure accent à 38 % |

**Largeurs** : sous 1080 px, « Next up » et l'activité disparaissent et le panneau du haut prend toute la largeur. Sous 920 px, les actions n'ont plus que leur icône et le logotype disparaît. Les colonnes passent à 3 puis 2 et la grille défile. Taille minimale de fenêtre : 720 × 480.

Avec plus de 4 dossiers, poser chaque dossier sous la colonne la plus courte.

## Couleurs

Aucune nouvelle couleur : `background`, `border`, `muted_foreground`, `primary` du thème, et `surface_raised`, `accent_muted`, `accent_2` de `style::tokens`. Les thèmes d'extension s'appliquent donc tout seuls.

## Performance

- **Fond.** Aujourd'hui `Dots` demande une image par frame pendant ses trajets, et `Home` contient cette vue sans cache : d'après le code (à mesurer), tout l'accueil est reconstruit à chaque frame. Remplacer la promenade au hasard : la lumière va sous la colonne active en 320 ms (`cubic-bezier(.76,0,.24,1)`), puis s'arrête. **Aucune image demandée au repos.** Réduction des animations du système : pas de trajet.
- **Vues.** Garder la grille et le panneau du haut dans des vues à part, mises en cache (`Entity::cached`), pour que la lumière ou la frappe ne redessine pas les lignes.
- **Première image** depuis `load_recent()` seul, puis Git et stacks au fil de l'eau comme maintenant. Conserver le dernier état lu (par ex. dans `home.json`) pour l'afficher tout de suite, puis le rafraîchir.
- **Activité, stack détaillée, scripts** : lus pour le seul projet en surbrillance, et gardés en mémoire.
- À vérifier après coup : zéro frame dessinée au repos, curseur et animations du système à part.

## Ce qui existe, ce qui manque

| Donnée ou action | Source |
|---|---|
| Projets, dossiers, date d'ouverture | `RecentProject`, `Store::set_recent_folder`, `forget_recent` |
| Branche, modifications, avance, retard, dernier commit | `Shell::git_overview` |
| Stack, scripts | `detect_profile` |
| Sessions d'agents : projet, permissions, fichiers à relire | `absinthe_agents::journal::load_sessions` → `SessionInfo` |
| Fenêtres ouvertes d'un projet | `workbench::windows_of` |
| Ouvrir, cloner, SSH | `Home::open`, `CloneDialog`, `SshDialog` |
| **À ajouter** : commits par jour sur 28 jours | `git log --since` dans `crates/git/src/log.rs` |
| **À ajouter** : préremplir `CloneDialog` et `SshDialog` | paramètre de `open` |
| **À ajouter** : ouvrir un projet et lancer un script, ou y ouvrir un terminal | après l'ouverture, `Workbench::run_task` / `terminal_in` |
| **À ajouter** : glisser une ligne vers un dossier | `on_drag` / `on_drop`, comme `workbench/toolbar.rs` |
| **À ajouter** : « Add all my repositories » | chaque dépôt Git d'un dossier parent, à un niveau de profondeur |

Projet non approuvé (mode restreint) : seule la branche est connue, les autres faits sont omis. Un script lancé depuis l'accueil suit les mêmes règles de confiance et d'approbation que `run_task` ; ne pas les contourner.

Projet distant (`ssh://`) : garder l'étiquette « REMOTE » de la ligne actuelle, à la place de la branche. Dossier disparu : garder le message actuel à l'ouverture.

Tout élément dont la fonction n'est pas encore prête est masqué, pas affiché inactif.

## Textes

La maquette est en anglais. Chaque texte passe par `tr!` ou `trn!`, avec sa clé `rs.app.home.*` dans `locales/en.json` **et** `locales/fr.json` (voir `CLAUDE.md`). Réutiliser les clés `home.*` existantes quand le sens est le même. Vérifier : `cargo test -p absinthe-i18n`.

## Avant de dire que c'est fini

- [ ] Un clic ouvre, dans les deux thèmes, sous Windows et macOS
- [ ] Tout se fait au clavier, champ toujours actif
- [ ] Traverser la grille avec la souris ne change pas le panneau du haut
- [ ] Une recherche ne déplace aucune ligne
- [ ] Largeurs 1280, 1080, 920 et 720 px ; 0, 1, 34 et 200 projets
- [ ] Projet non approuvé, distant, supprimé, sans Git
- [ ] Rien ne se redessine au repos
