# Toolkit de composants, lot 2 : la saisie — conception

## Pourquoi

Les extensions doivent pouvoir faire de vrais formulaires dans leurs panneaux. Aujourd'hui elles n'ont que du texte,
des cases, des listes et un curseur, aucun moyen de montrer une erreur sur un champ, et un mot de passe tapé serait
affiché et écrit en clair dans `panel-<nom>.json`.

## Objectifs

- Secret, nombre, date, couleur, liste à recherche, message d'erreur sur un champ. À l'allure d'Absinthe.
- **L'IDE n'écrit jamais un secret**, et un élément ajouté plus tard ne peut pas l'oublier.
- Galerie et guide à jour. API **1.5** ; les extensions existantes ne changent pas.

## Non-objectifs

Règles de validation vérifiées par l'application, plages de dates, heure, choix multiple, recherche faite par
l'extension, secret sur plusieurs lignes, effacement de la mémoire vive (zeroize), lots 3 à 5.

## Anti-objectifs

- Un widget brut de la bibliothèque, sans l'habillage de l'application.
- Protéger un secret d'après son nom ou son libellé.
- Promettre plus qu'on ne tient : l'extension reçoit le secret et en est responsable.

## Approches

**Validation.** A : l'extension donne `error` (retenue par l'auteur : toutes les règles possibles, peu de code, un
aller-retour). B : règles déclarées et vérifiées par l'application (immédiat, mais catalogue fermé). C : les deux.

**Secrets** (« robuste et durable », laissé au constructeur).
- Filtrer les ids secrets au moment d'écrire le fichier : petit, mais tout nouveau chemin peut l'oublier.
- **Retenue : le secret n'entre jamais dans les valeurs gardées**, et chaque élément déclare où va son état.
- L'application range elle-même le secret au trousseau : l'extension a besoin de la valeur, et `secret-set` existe.

## Secrets

`input { id, secret: true }` : champ masqué, avec le bouton pour le montrer. Une ancienne version de l'IDE refuse le
champ inconnu : elle n'affiche jamais un secret en clair.

1. **Une seule fonction** dit où va l'état d'un élément : disque, mémoire (popover, dialogue) ou secret. Son `match`
   n'a pas de cas par défaut : un nouvel élément ne compile pas tant qu'il n'est pas classé.
2. Les secrets sont dans leur propre table, en mémoire ; l'écriture sur disque ne la voit pas.
3. **Envoi** : avec les évènements `click` et `submit` seulement, dans `values`. Jamais à l'ouverture, à la frappe
   d'un autre champ, au survol ni au glissement.
4. **Vue refusée** si un champ secret a `value` non vide, `change`, `lines` au-dessus de 1 ou `fill`, ou si son id
   sert à un autre élément. `value: ""` vide le champ.
5. **Oubli** : le secret disparaît quand le champ quitte la vue, ou avec le panneau (fermé, extension désactivée).
6. **Changement de nature** : un id qui devient secret est retiré du disque ; un secret qui devient un champ ordinaire
   repart vide.
7. Le guide dit de garder un secret avec `secret-set` (trousseau, permission `secrets`), jamais avec `storage-set`,
   et de ne pas le renvoyer dans une vue.

## Les nouveaux éléments

Valeurs en texte, comme les autres ; absentes, l'application les garde. Chacun envoie `change` quand la valeur est
validée.

| Élément | Champs | Valeur | Notes |
|---|---|---|---|
| `number` | `id, value?, min?, max?, step?, placeholder?` | `"8080"` | boutons − et +, flèches ; ramené dans les bornes en quittant le champ ; vide permis |
| `date` | `id, value?, min?, max?, placeholder?` | `"2026-12-25"` | calendrier, affiché selon la langue |
| `color` | `id, value?` | `"#rrggbb"` | |
| `combobox` | `id, options, selected?, placeholder?` | id du choix | filtre fait dans l'application ; compte comme `select` dans les limites |

`number`, `date`, `color` et `combobox` ne vont pas dans une ligne de liste virtuelle (état propre), comme la saisie.
Permis dans les popovers et dialogues.

Une valeur, une borne ou un pas illisible (`min` ≥ `max`, date impossible…) : vue refusée, comme pour `slider`.

## Erreur sur un champ

`error?: string` sur `input`, `number`, `date`, `color`, `select` et `combobox` : bordure rouge et texte dessous, lu
par les lecteurs d'écran. L'extension le traduit (`context.locale`) et le retire en renvoyant le champ sans `error`.

## SDK

```rust
input("token").secret().error("Jeton refusé")
number("port").min(1.).max(65535.)
date("since").min("2026-01-01")
color("accent")
combobox("branch", [choice("main", "main")]).placeholder("Branche…")
```

`Panel` calcule les différences avec ces éléments.

## Vérification

- Tests : un secret n'est ni dans le fichier ni dans les évènements autres que `click` et `submit` ; les refus du
  point 4 ; les changements de nature ; bornes et formats ; `error` à travers une mise à jour partielle.
- Dans l'application : onglet « Saisie » de la galerie, clavier (AZERTY) et souris, thèmes sombre et clair, en
  anglais et en français, à côté des maquettes `docs/design`. Vérifier qu'on ne peut pas copier un champ masqué.
- Textes de l'interface dans `en.json` et `fr.json` ; guide `docs/book`.

## Laissé au constructeur

Les widgets à habiller (`number_input`, `date_picker`, `color_picker`, `combobox` de la bibliothèque), les noms
internes et le découpage.
