# Toolkit, lot 5 : éditeur de code et comparaison

Approuvé le 2026-12-25.

## But

Les extensions montrent et font modifier du code dans leurs panneaux, et montrent des différences. Dernier lot du
chantier décrit dans `2026-12-24-toolkit-socle-design.md`.

## Approches

- **Deux éléments de panneau** (retenue) : `editor` et `diff`, dessinés avec l'éditeur et la comparaison de la
  bibliothèque embarquée.
- Ouvrir les onglets de l'IDE à la demande de l'extension : rien n'est intégré au panneau.

## `editor`

`id`, `value`, `language` (coloration), `read_only`, `change`, `height` (80 à 800, 300 par défaut), `fill`.

- Le texte est gardé comme celui d'un champ et envoyé dans `values` ; `change` suit la frappe si demandé.
- 256 Ko au plus (vue refusée ; la saisie au-delà est rejetée) ; 4 éditeurs au plus par vue.
- Numéros de ligne, recherche ; en lecture seule on peut sélectionner et copier. Pas de serveur de langage.

## `diff`

`id`, soit `before` et `after` (256 Ko chacun), soit `patch` (format de `git diff`, 512 Ko), `path` (nom affiché et
langage), `split` (côte à côte ; unifié sinon), `height`, `fill`.

- Lecture seule. Textes identiques : « Aucune différence ». Patch illisible : message à la place (en, fr).
- 4 comparaisons au plus par vue.

API 1.7. Ni l'un ni l'autre dans une ligne virtuelle.

## Non-objectifs

Complétion, diagnostics, accepter ou refuser des blocs, fichiers binaires.

## Vérification

Tests du SDK, du contrôle et du calcul du patch ; galerie vue dans l'application (saisie, lecture seule, deux modes,
patch illisible, textes identiques, thèmes sombre et clair).
