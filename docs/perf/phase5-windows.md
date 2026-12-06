# Phase 5 — mesures sous Windows (bases de données, Docker)

Faites le 2026-12-06 sur un **build de débogage** (instance `com.seoloon.absinthe.verify`, données isolées), SQLite local
et Docker Desktop. Seules les mesures ci-dessous ont été prises ; les autres de la Task 13 ne l'ont **pas** été (voir en
bas). À refaire sur le build livré et sur le Mac 8 Go.

| Mesure | Résultat | Budget (conception §9) |
|---|---|---|
| Premier lot d'une table de 1 000 000 de lignes (SQLite) | 500 lignes affichées, « en pause » (la lecture s'arrête, le flux n'est pas consommé plus loin) | — |
| « Tout charger » sur 1 000 000 de lignes | 10,1 s (paquets de 5 000 lignes, jamais un message géant vers la fenêtre) | à comparer au budget du plan |
| Annulation d'un produit cartésien (1 000 000 × 1 000 000 lignes) déjà à 195 500 lignes chargées | 73 ms jusqu'à « annulée · 210 500 lignes lues » | < 500 ms (cible des tests des pilotes) |
| Création d'une base PostgreSQL 17-alpine (image déjà là) → connexion réelle prête | 2,5 s | — |
| Mémoire de la fenêtre pendant le million de lignes | de 394 Mo à 1 154 Mo (grille sur 1 000 000 lignes en mémoire côté interface) | à discuter : la grille garde tout en mémoire |

Notes :

- Les tests des pilotes (PostgreSQL, MySQL/MariaDB) vérifient l'annulation (`cancel()` < 500 ms ; MariaDB : l'instruction
  suivante peut prendre ~3 s après un `KILL QUERY`, la connexion est vidée avant).
- La mémoire d'un million de lignes (+760 Mo) est un point faible : le plafond de 64 Mo du flux est côté cœur, mais
  l'interface garde les lignes reçues. À traiter par un fenêtrage des lignes si le budget l'exige.

## Non mesuré

Démarrage, événement Docker → liste (100 conteneurs du faux moteur), journaux à 10 000 lignes/s, grille 100 000 × 30,
10 M de lignes, schéma de 5 000 tables, fichier distant 100 Kio / dossier de 1 000 entrées sur lien de 50 ms, écho du
terminal distant, reconnexion, mémoire par connexion SSH, taille de l'installateur. Le distant est intégré mais ses mesures
n'ont pas été prises (pas de lien à latence contrôlée ici).
