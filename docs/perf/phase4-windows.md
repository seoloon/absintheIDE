# Phase 4 — mesures sous Windows (agents IA)

Faites le 2026-12-06 avec le faux agent ACP (`crates/agents/src/bin/fake_acp_agent.rs`), sur un **build de débogage** de
l'IDE (instance `com.seoloon.absinthe.verify`, données isolées), projet Git de test. Les chiffres d'un build livré seront
meilleurs côté Rust ; les durées dominées par `git` (processus externe) sont comparables. À refaire sur le build livré
et sur le Mac 8 Go (gabarit : `phase4-macos.md`, à remplir).

## Scénario

Un tour de 2 200 événements : 200 fichiers écrits dans la copie de session (400 lignes chacun), 500 appels d'outil,
1 500 fragments de message.

| Mesure | Avant correction | Après | Budget (conception §11) |
|---|---|---|---|
| Création d'une session (copie worktree comprise) | 0,83 s | 0,80 s | — |
| Tour complet (écritures, événements, comparaisons répétées) | 22,9 s | **3,8 s** | — |
| `proposals_list` (200 fichiers changés) | **88 s** | **0,26 s** | < 1 s |
| `proposals_file` (un fichier) | 21,9 s | **0,45 s** | < 0,5 s |
| Page d'historique (50 lignes) | 18 ms | 16 ms | — |

### Cause et correction

La comparaison relisait la base de chaque fichier par `git cat-file`, **un processus (jusqu'à trois pour un fichier
absent de la base) par fichier**, et à chaque salve d'écritures. Correction (`Repo::files_at`, `Copy::bases`) : un seul
`ls-tree` dit quels fichiers existent dans le commit de base (un fichier absent ne coûte aucun processus), les autres
sont lus huit à la fois. `proposals_file` ne compare plus que le fichier demandé (sauf créé / supprimé : un renommage
a besoin des autres). Test : `files_at_reads_many_files_like_file_at`.

## Mémoire et défilement (build de débogage, faux agent)

| Mesure | Résultat | Budget |
|---|---|---|
| Mémoire d'une session (processus de l'agent), 3 sessions | 4,2 Mo chacune (le faux agent est minuscule : un vrai agent pèse 150 à 400 Mo, à mesurer sur le Mac 8 Go) | — |
| Défilement d'une conversation de 501 blocs (2 000 événements fusionnés), 348 images | p50 8,3 ms, **p95 11,7 ms**, max 21 ms | 60 ips (16,7 ms) au p95 : tenu |

La mesure de mémoire n'est faite que lorsqu'un panneau Sessions est ouvert (toutes les 5 s), par conception.

## Non mesuré

- Mémoire avec de vrais agents (Claude Code, Codex), latence fragment → affichage et permission → carte, 10 sessions
  enregistrées au démarrage, acceptation d'un fichier de 10 000 lignes : à faire à la main avec l'auteur (liste
  `docs/checklists/phase4.md`) et sur le Mac 8 Go (`phase4-macos.md`).
