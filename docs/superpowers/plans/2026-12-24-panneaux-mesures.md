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
