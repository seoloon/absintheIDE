# Phase 3 — Productivité (Git, palette, recherche, dépendances, profils) : plan d'implémentation

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.
>
> **Statut : provisoire, sans séance de conception.** Avant exécution : courte conception validée par l'auteur, puis détail des étapes. Décisions *(choix de l'assistant)* à confirmer.

**Goal:** Faire de l'IDE l'outil du quotidien sans terminal : Git complet, palette de commandes `Ctrl/Cmd+K`, actions rapides contextuelles, recherche dans tout le projet, comparaison de fichiers, détection de projet, autocomplétion dans le terminal, gestion des dépendances, raccourcis personnalisables.

**Architecture:** *(choix de l'assistant)* **Git via la commande `git`** (sorties `--porcelain=v2 -z`, `log --format` à séparateurs NUL) plutôt que libgit2/gix. On respecte ainsi la configuration, les hooks, les gestionnaires d'identifiants, la signature GPG et les worktrees de l'utilisateur sans rien réimplémenter. C'est aussi ce que font VS Code et JetBrains. Les commandes s'exécutent dans le cœur, jamais dans la vue ; une seule opération d'écriture à la fois par dépôt (file d'attente).
Palette : un **registre de commandes** unique (cœur + interface) alimente palette, menus, raccourcis et actions rapides : une commande n'est déclarée qu'une fois.

**Tech Stack:** git ≥ 2.40 (vérifié au démarrage), `@codemirror/merge`, `ignore` + `grep-searcher` + `grep-regex` (moteur de ripgrep), `nucleo` (recherche floue), `CommandPalette` de cscl-ui, intégration shell (séquences OSC 133/633 : PowerShell, zsh, bash, fish), spécifications de commandes au format Fig (`@withfig/autocomplete`, MIT), `cargo metadata`, index « sparse » de crates.io, `npm/pnpm/yarn/bun outdated --json`, `uv`.

**Spec:** cahier §4.1 (recherche, comparaison), §6, §7, §11.

## Global Constraints

- Aucune modification silencieuse des manifestes ou lockfiles : chaque action affiche la commande exacte et les fichiers touchés, puis s'exécute après confirmation dans un terminal visible (cahier §7).
- Opérations Git destructrices (`reset --hard`, abandon de modifications, suppression de branche non fusionnée, `push --force`) : confirmation explicite qui nomme ce qui sera perdu.
- La palette s'ouvre en < 50 ms et filtre 100 000 fichiers en < 30 ms par frappe *(budgets proposés par l'assistant)*.
- Recherche dans le projet : respecte `.gitignore`, annulable, résultats en flux continu, ne bloque jamais l'interface.

## Review Focus

1. **Dépôt en plein rebase / merge avec conflits** à l'ouverture → état affiché clairement, actions « continuer / abandonner » disponibles. → test `git::status_detects_rebase_in_progress` (Task 1).
2. **Noms de fichiers avec espaces, accents, retours à la ligne** → statut et diff corrects (sortie `-z`). → test `git::porcelain_v2_parses_unicode_and_newline_paths` (Task 1).
3. **Push refusé (non fast-forward) ou authentification demandée** → message clair, aucune invite bloquée en arrière-plan (`GIT_TERMINAL_PROMPT=0`, gestionnaire d'identifiants système). → test `git::push_rejected_is_reported` (Task 1).
4. **Recherche dans un dépôt énorme ou avec fichiers binaires** → binaires ignorés, annulation immédiate. → test `search::skips_binary_and_cancels` (Task 4).
5. **Projet sans lockfile ou avec plusieurs gestionnaires** (package-lock + pnpm-lock) → l'IDE le signale au lieu d'en choisir un en silence. → test `detect::conflicting_lockfiles_reported` (Task 6).
6. **Programme plein écran ou interactif dans le terminal** (`vim`, `htop`, invite `y/n`, mot de passe) → aucune suggestion, aucune touche interceptée ; suggestions seulement quand l'intégration shell indique une ligne de commande en cours de saisie. → test `term_complete::no_suggestions_outside_prompt` (Task 7).

---

### Task 1: Cœur Git (crate `absinthe-git`)

**Interfaces :** `Repo::open(path)`, `status() -> Status { branch, upstream, ahead, behind, state: Clean|Merging|Rebasing|CherryPicking, entries: Vec<Entry> }`, `diff(path, staged) -> String`, `stage(paths)`, `unstage(paths)`, `stage_hunk(patch)` (`git apply --cached`), `commit(msg, amend)`, `branches()`, `checkout`, `create_branch`, `delete_branch(force)`, `log(range, limit, skip) -> Vec<Commit>`, `fetch/pull/push(remote, opts)`, `remotes()` + ajout/suppression, `stash_list/push/apply/pop/drop`, `worktree_list/add/remove`, `conflicts() -> Vec<Conflict>`, `checkout_conflict_version(path, Ours|Theirs)`.
- [ ] Tests sur dépôts temporaires créés par le test : ceux du Review Focus + `stage_single_hunk`, `amend_keeps_author`, `stash_roundtrip`, `worktree_add_and_list`.

### Task 2: Interface Git
- [ ] Panneaux : Modifications (indexer/désindexer fichier et bloc, message de commit, amend), Branches, Historique (graphe des commits, virtualisé), Remotes, Stash, Worktrees. Diff interactif et **résolution de conflits à trois volets** avec `@codemirror/merge`. Barre d'état : branche, en avance/en retard.
- [ ] Rafraîchissement sur `FsChanged` touchant `.git/` (regroupé).

### Task 3: Forges
- [ ] *(choix de l'assistant)* GitHub via la CLI `gh` si présente (liste et création de PR, état de la CI de la branche). Autres forges : lien « ouvrir dans le navigateur » déduit de l'URL du remote. Rien d'autre tant que l'auteur n'en exprime pas le besoin.

### Task 4: Recherche dans le projet (crate `absinthe-search`)
**Interfaces :** `search(root, query: Query { pattern, regex, case, whole_word, include, exclude }, cancel: CancellationToken) -> impl Stream<Item = FileMatches>` ; `replace_all(matches, replacement)` via les documents du cœur (annulable dans l'éditeur, aperçu avant application).
- [ ] Tests : `respects_gitignore`, `skips_binary_and_cancels`, `regex_capture_replace`.
- [ ] Panneau « Rechercher » (fenêtre détachable comme les autres).

### Task 5: Registre de commandes, palette, raccourcis, actions rapides
**Interfaces (TS) :** `registerCommand({ id, title, category, when?: (ctx) => boolean, run: (ctx) => void, keybinding? })` ; `Ctx = { window, workspace?, file?, language?, selection?, diagnosticsAtCursor? }`.
- [ ] Palette `Ctrl/Cmd+K` (`CommandPalette` cscl-ui) : commandes, fichiers (index `ignore` + `nucleo`, préfixe `>` pour les commandes, `@` symboles via LSP, `#` recherche texte), projets récents, scripts du projet, agents (Phase 4 : point d'extension prévu).
- [ ] Raccourcis personnalisables : `keybindings.json` utilisateur, conventions Windows/macOS, éditeur de raccourcis (`ShortcutRecorder` cscl-ui), détection des conflits.
- [ ] Actions rapides (`Alt+Entrée`, *choix de l'assistant*) : actions de code LSP + commandes dont `when` correspond au contexte.
- [ ] Comparaison de deux fichiers quelconques (« Comparer avec… ») avec `@codemirror/merge`.

### Task 6: Détection de projet et profils (crate `absinthe-project`)
**Interfaces :** `detect(root, fs) -> ProjectProfile { languages, frameworks: [Tauri, Slint, NextJs, React, …], package_managers, scripts: Vec<Script>, services: Vec<ServiceHint>, recommended_tools: Vec<ToolHint>, warnings }`. Détecteurs indépendants (un par technologie) ; un détecteur ne lit que des fichiers, n'exécute rien.
- [ ] Tests par fixture : `detect::tauri_app`, `detect::next_pnpm`, `detect::slint_app`, `detect::uv_project`, `detect::conflicting_lockfiles_reported`, `detect::compose_services_listed`.
- [ ] Profils : configurations d'exécution (`.absinthe/run.toml`, créées avec confirmation) proposées à partir des scripts détectés (`tauri dev`, `next dev`, `cargo run`…) ; outils manquants signalés avec la commande d'installation proposée.

### Task 7: Autocomplétion dans le terminal
**Demande de l'auteur (2026-12-02)** : taper `pnpm ` propose les scripts du projet ; même chose pour `cargo`, `git`, `docker`…

**Interfaces :** côté cœur, l'intégration shell suit l'état de chaque terminal (`Prompt | Input { line, cursor } | Running`) à partir des séquences OSC 133/633 émises par un script injecté au lancement du shell ; `complete(terminal, line, cursor) -> Vec<Suggestion { label, insert, kind, detail }>` ; sources : spécifications Fig embarquées (sous-commandes, options, arguments), scripts et binaires du projet (`ProjectProfile.scripts` de la Task 6), historique du terminal, chemins (par le trait `Fs`), branches Git (Task 1). Point d'extension pour d'autres sources (Docker en Phase 5).
- [ ] Script d'intégration par shell (PowerShell 5.1 et 7, zsh, bash, fish), injecté sans modifier les fichiers de configuration de l'utilisateur ; désactivable dans Réglages ; shell non reconnu → terminal normal, sans suggestions.
- [ ] Interface : menu de suggestions au-dessus du curseur du terminal (même rendu que la complétion de l'éditeur), ouverture automatique après un espace ou à la demande (`Ctrl+Espace`), `Tab` / `Entrée` pour accepter, `Échap` pour fermer ; raccourcis dans `BINDINGS` et entrée visible (menu du terminal).
- [ ] *(choix de l'assistant)* Les « générateurs » des spécifications Fig qui exécutent une commande (ex. liste des branches) ne sont pas exécutés : remplacés par les sources du cœur (Git, scripts, Fs). Aucune commande lancée pour compléter.
- [ ] Tests : `term_complete::no_suggestions_outside_prompt`, `term_complete::pnpm_lists_project_scripts`, `term_complete::cargo_subcommands_and_flags`, `term_complete::paths_with_spaces_are_quoted`, `shell_integration::parses_osc_133_and_633` ; vérification réelle PowerShell (Windows) et zsh (macOS).

### Task 8: Dépendances
- [ ] Panneau Dépendances par gestionnaire : Cargo (`cargo metadata` + dernière version via l'index sparse de crates.io), npm/pnpm/yarn/bun (`outdated --json`), uv/pip (`uv pip list --outdated --format json`). Afficher version, dernière version, type (dev/prod), problèmes (`cargo audit` / `npm audit` si installés, à la demande).
- [ ] Actions ajouter / mettre à jour / supprimer → commande du gestionnaire (`cargo add`, `pnpm add`…) **affichée puis exécutée après confirmation** ; jamais d'édition directe du manifeste.
- [ ] Tests : analyse des sorties JSON réelles (fixtures) pour chaque gestionnaire.

### Task 9: Mesures et point de passage
- [ ] Latence des suggestions du terminal (frappe → menu, objectif proposé < 50 ms) ; budgets palette et recherche mesurés sur un gros dépôt (ex. clone de `rust-lang/rust`), Windows + Mac ; `docs/checklists/phase3.md`.
