# Plan : toolkit lot 3, composants assemblés

> **For agentic workers:** REQUIRED SUB-SKILL: superpowers:executing-plans.

**Goal:** huit assemblages dans `absinthe-plugin-ui`, montrés par la galerie.
**Architecture:** un module `compose.rs`, fonctions pures rendant des `Node` existants.
**Tech Stack:** Rust, `absinthe-plugin-ui`.
**Spec:** `docs/superpowers/specs/2026-12-25-toolkit-composites-design.md`

## Global Constraints

API inchangée (1.5) ; IDE inchangé ; aucun texte écrit par le SDK ; guide en anglais ; pas de push sans accord.

## Review Focus

- page 0 ou au-delà du total, 0 page : la pagination reste cohérente.
- étape courante inconnue, listes vides : pas de panique.
- les vues produites passent le contrôle de l'IDE.
- lisibles en thème clair et sombre, dans un panneau étroit.

### Task 1: le module

**Files:** Create `crates/plugin-ui/src/compose.rs` ; Modify `crates/plugin-ui/src/lib.rs`.
**Interfaces:** Produces `card`, `alert(Tone, ..)`, `toolbar`, `accordion`, `breadcrumb`, `pagination`, `steps`,
`form`, `Event::part`.

- [ ] Tests dans `compose.rs`, les voir échouer (`cargo test -p absinthe-plugin-ui`).
- [ ] Écrire les fonctions, les voir passer. Commit.

### Task 2: galerie et guide

**Files:** `examples/plugins/ui-gallery/{src/lib.rs,README.md,absinthe-plugin.toml}`, `docs/book/src/plugins-guide.md`.

- [ ] Onglet « Composed » ; reconstruire le wasm ; vérifier à l'écran (sombre, clair). Commit.
