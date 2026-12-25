# Plan : toolkit lot 5, éditeur et comparaison

> **For agentic workers:** REQUIRED SUB-SKILL: superpowers:executing-plans.

**Goal:** les éléments `editor` et `diff` (API 1.7).
**Architecture:** types dans `plugin-ui`, contrôle dans `plugins/view.rs`, états dans `panel.rs`, dessin dans
`app/src/plugins/code.rs`.
**Spec:** `docs/superpowers/specs/2026-12-25-toolkit-code-design.md`

## Global Constraints

API 1.7.0 ; 256 Ko par texte, 512 Ko par patch ; 4 éditeurs et 4 comparaisons ; hauteur 80 à 800 ; textes en et fr ;
pas de push sans accord.

## Review Focus

- une mise à jour pendant la frappe ne replace pas le curseur.
- un éditeur ou une comparaison retiré puis remis, ou changeant de langage : pas de panique, contenu à jour.
- patch illisible ou vide : message, pas de panique.
- la molette sur un éditeur dans un panneau qui défile reste utilisable.

### Task 1: types, contrôle, API
- [ ] Tests, échec, code, succès. Commit.
### Task 2: états et dessin
- [ ] Test du calcul du patch, échec, code, succès. Commit.
### Task 3: galerie et guide
- [ ] Onglet « Code », guide, vérification à l'écran. Commit.
