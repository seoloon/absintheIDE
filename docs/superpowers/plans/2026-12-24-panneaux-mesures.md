# Panneaux d'extension : mesures (machine de l'auteur, `release` sans LTO, fenêtre 1280 × 720)

Temps d'une image (construction, mise en page, peinture), `ABSINTHE_PANEL_TIMING`. Panneau : un bouton, un texte et une
table de 1 600 lignes (4 802 éléments, la limite d'alors).

| | Avant |
|---|---|
| `parse` + vérification (68 Kio, test `bench_views`) | 0,9 ms |
| Image sans changement (survol) | 23 à 26 ms |
| Image après un changement de texte | 38 à 55 ms |

Lecture : le coût est presque entièrement dans le dessin.
