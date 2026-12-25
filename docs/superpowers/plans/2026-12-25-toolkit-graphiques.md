# Plan : toolkit lot 4, graphiques

> **For agentic workers:** REQUIRED SUB-SKILL: superpowers:executing-plans.

**Goal:** un élément `chart` (API 1.6).
**Architecture:** type dans `plugin-ui`, contrôle dans `plugins/view.rs`, dessin dans `app/src/plugins/chart.rs` avec
les graphiques de `gpui-component`.
**Spec:** `docs/superpowers/specs/2026-12-25-toolkit-graphiques-design.md`

## Global Constraints

API 1.6.0 ; 1 à 5 séries (1 pour bar, pie, donut) ; 500 libellés ; |v| ≤ 1e15 ; hauteur 80 à 600 ; nombres selon la
langue ; pas de push sans accord.

## Review Focus

- aucun libellé, camembert dont la somme est nulle : rien n'est dessiné, pas de panique.
- valeurs négatives, toutes égales, libellés répétés : pas de panique, points distincts.
- un graphique dans une rangée, un popover ou un panneau étroit garde sa taille.

### Task 1: type, contrôle, API

- [ ] Tests (`plugin-ui`, `plugins`), les voir échouer, écrire, les voir passer. Commit.

### Task 2: dessin

- [ ] Tests des fonctions pures (`app`), `chart.rs`, un bras dans `draw.rs`. Commit.

### Task 3: galerie et guide

- [ ] Onglet « Charts », guide, vérification à l'écran. Commit.
