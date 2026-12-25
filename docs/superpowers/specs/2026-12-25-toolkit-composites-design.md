# Toolkit, lot 3 : les composants assemblés

Approuvé le 2026-12-25.

## But

Donner aux auteurs d'extensions les assemblages courants sans qu'ils les réécrivent. Lot 3 du chantier décrit dans
`2026-12-24-toolkit-socle-design.md`.

## Approches

- **Dans le SDK** (retenue, déjà tranchée au lot 1) : des fonctions Rust de `absinthe-plugin-ui` qui assemblent les
  éléments existants. Rien à changer dans l'IDE ni dans l'API.
- Des éléments natifs : homogènes, mais une version d'API de plus sans rien apporter ici.

## Composants

`card`, `alert` (info, succès, attention, erreur), `toolbar`, `accordion` (plusieurs sections ouvertes à la fois),
`breadcrumb`, `pagination`, `steps`, `form`.

- Un clic sur une partie d'un composant porte l'id `{id}:{partie}` ; `Event::part(id)` rend la partie.
- Le SDK n'écrit aucun texte : les libellés viennent de l'auteur.
- L'état des accordéons et des champs est gardé par l'IDE ; page, niveau et étape par l'extension.

## Limite connue

Les boutons des panneaux ne prennent pas le focus au clavier (vrai de tous les panneaux, pas de ce lot).

## Non-objectifs

Lots 4 et 5, accordéon à une seule section ouverte, nouveaux éléments natifs.

## Vérification

Tests du SDK ; les vues produites passent le contrôle de l'IDE ; galerie vue dans l'application (thèmes sombre et
clair).
