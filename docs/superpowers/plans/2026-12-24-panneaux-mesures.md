# Panneaux d'extension : mesures (machine de l'auteur, `release` sans LTO, fenêtre 1280 × 720)

Panneau : un bouton, un texte et une table de 1 600 lignes (4 802 éléments). `ABSINTHE_PANEL_TIMING` : construction,
mise en page et peinture d'une image (chrono pris à la peinture, sans l'attente de l'écran), 6 clics.

| | Avant | Listes virtualisées |
|---|---|---|
| Image, médiane | 20,5 ms | 0,6 ms |
| Image, 9 sur 10 | 50 ms | 0,9 ms |
| Image, au pire | 79 ms | 6,3 ms |
| `parse` + vérification (68 Kio, test `bench_views`) | 0,9 ms | inchangé |

Le premier relevé (23 à 55 ms, pris à l'image suivante) comptait l'attente de l'écran ; il est remplacé par celui-ci.

## Après les mises à jour partielles (`ui-gallery`, onglet « Large » : console et table de 2 500 × 4)

| | |
|---|---|
| Image après un clic (un texte change) | 0,6 à 2,1 ms |
| Traitement d'une mise à jour d'un texte à côté de 10 000 cellules (`bench_views`) | 0,6 ms |
| Objectif de la conception (16 ms côté application) | tenu |

Non mesuré : le temps passé dans l'extension à reconstruire sa vue et à calculer la différence ; la console à 1 000
lignes par seconde en continu (essayée par paquets de 1 000 lignes au clic).

## Après la relecture finale

1 000 lignes ajoutées une par une à un journal plein (80 caractères) : 0,3 s au total (`bench_views`), soit 0,3 ms
l’ajout. Le flux continu n’a pas été essayé dans l’application.
