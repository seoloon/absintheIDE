# Toolkit, lot 4 : les graphiques

Approuvé le 2026-12-25.

## But

Les extensions montrent des données en graphiques qui s'adaptent au panneau et suivent le thème. Lot 4 du chantier
décrit dans `2026-12-24-toolkit-socle-design.md`.

## Approches

- **Élément `chart` natif** (retenue) : l'extension envoie les données, l'IDE dessine avec les graphiques de la
  bibliothèque embarquée. Largeur du panneau, infobulles, thème. API 1.6.
- Composant du SDK sur le canevas : rien à changer dans l'IDE, mais taille fixe et sans infobulles.

## L'élément

`chart` : `kind` (`line`, `area`, `bar`, `pie`, `donut`), `labels`, `series` (`name`, `values`, `color` facultative),
`height` (80 à 600, 200 par défaut), `description` (lue par les lecteurs d'écran ; les noms des séries sinon).

- Courbe et aire : 1 à 5 séries. Barres, camembert, anneau : une seule.
- Chaque série a autant de valeurs que de libellés ; 500 libellés au plus ; valeurs finies, de valeur absolue 1e15 au
  plus ; camembert : valeurs positives ou nulles. Sinon la vue est refusée.
- Légende dès deux séries, et pour le camembert (une couleur par libellé).
- Les nombres suivent la langue de l'IDE.
- Affichage seulement : pas d'événement, pas d'état gardé. Pas dans une ligne virtuelle.

## Non-objectifs

Chandeliers, radar, Sankey, barres groupées ou empilées, clic sur un point, zoom, lot 5.

## Vérification

Tests du SDK, du contrôle et des fonctions de mise en forme ; galerie vue dans l'application (chaque type, valeurs
négatives, libellés répétés, données vides, thèmes sombre et clair).
