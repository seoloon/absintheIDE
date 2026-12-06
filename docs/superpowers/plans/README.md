# Feuille de route — plans d'implémentation

| Phase | Plan | Conception | Statut |
|---|---|---|---|
| 0 — Prototype mesuré | `2026-12-02-phase0-prototype.md` | `specs/2026-12-02-phase0-1-fondations-design.md` | fait sous Windows ; vérification souris + macOS en attente (auteur) |
| 1 — Fondations | `2026-12-02-phase1-fondations.md` | idem | faite sous Windows (mesures `docs/perf/phase1-windows.md`) ; souris + macOS en attente (auteur, `docs/checklists/phase1.md`) |
| 2 — Intelligence (LSP, DAP) | `2026-12-02-phase2-intelligence.md` | `specs/2026-12-02-phase2-intelligence-design.md` (rédigée par l'assistant, validée par l'auteur le 2026-12-04) ; ADR 0007 | faite sous Windows (Tasks 1–11, dont 5b « serveurs livrés » et 5c « menus contextuels ») ; revue finale faite et corrigée (36b3fbb) ; mesures `docs/perf/phase2-windows.md` (mémoire au-dessus du budget à cause de rust-analyzer) ; souris + macOS en attente (auteur, `docs/checklists/phase2.md`) ; envoi des diagnostics à l'agent en Phase 4 |
| 3 — Productivité (Git, palette, recherche, dépendances, autocomplétion du terminal) | `2026-12-02-phase3-productivite.md` | `specs/2026-12-04-phase3-productivite-design.md` (rédigée par l'assistant, validée par l'auteur le 2026-12-04 ; §12 confiance par projet ajoutée à sa demande) | faite sous Windows (Tasks 1–14, dont 8b « barre de titre et liberté des panneaux » et 14 « confiance par projet ») ; revue finale faite et corrigée (`bbf79e1`) ; mesures `docs/perf/phase3-windows.md` (non tenus : palette frappe → fichiers 61,9 ms p95 sur 100 000 chemins, diff de 10 000 lignes ~143 ms, terminal 50 Mo répété 117 ms médiane ; la liste de recherche virtualisée et le diff précis sont corrigés par la vague finale) ; souris + macOS en attente (auteur, `docs/checklists/phase3.md`, `docs/perf/phase3-macos.md`) |
| 4 — Agents IA | `2026-12-02-phase4-agents.md` | `specs/2026-12-04-phase4-agents-design.md` (rédigée par l'assistant, validée par l'auteur le 2026-12-04) ; ADR 0008 à rédiger en Task 1 | plan détaillé, conception validée (11 tâches : 4a cœur — client ACP, copie de session, propositions, sessions et permissions, branchement ; 4b interface — conversation, tableau de bord, relecture, « Corriger avec l'agent » ; 4c réglages et MCP, mesures) ; prérequis : Phase 3 |
| 5 — Docker, bases de données, SSH | `2026-12-02-phase5-outils-avances.md` | `specs/2026-12-04-phase5-outils-avances-design.md` (rédigée par l'assistant, validée par l'auteur le 2026-12-04) ; ADR 0009 à rédiger en Task 1 | **en cours (partiel, 2026-12-06 : 5a, 5b, 12b faits ; 5c socle seulement ; 13 partiel — `docs/checklists/phase5.md`)** ; plan détaillé, conception validée (14 tâches : 5a Docker — moteur, panneau, Compose, autocomplétion ; 5b bases de données — socle et SQLite, pilotes, explorateur, éditeur SQL et grille, bases de test et environnements ; 5c distant — hôte du projet, SSH, hôte distant, projets distants, tunnels/Docker/agents distants, accueil du jet-01 (12b, ajoutée le 2026-12-06) ; 5d mesures) ; prérequis : Phases 3 et 4 |
| 6 — Plugins, sécurité, distribution | `2026-12-02-phase6-extensibilite.md` | `specs/2026-12-04-phase6-extensibilite-design.md` (rédigée par l'assistant, validée par l'auteur le 2026-12-04) | plan détaillé, conception validée (16 tâches : 6a identité Seoloon et `com.seoloon.absinthe`, journaux, diagnostic, réglages ; 6b plugins déclaratifs / WASM / panneaux, distribution ; 6c installateurs et mises à jour ; 6d sécurité, performances, documentation) ; prérequis : Phase 5 |
| 7 — Finition (fidélité au design, complétion, fluidité, dette) | `2026-12-03-phase7-finition.md` | aucune (demande de l'auteur, 2026-12-03) | provisoire |
| Bonus — Build distant (PC → Mac par SSH) | `2026-12-05-bonus-build-distant.md` | section « Faisabilité » du plan (à valider par l'auteur, 4 décisions) | facultatif ; prérequis : Phase 5 Tasks 9 et 10 |

## Règle de révision

Les plans des phases 1 à 6 ont été écrits le 2026-12-02, avant toute mesure. Ils **peuvent et doivent changer** :

1. **Avant de démarrer une phase**, relire son plan à la lumière des ADR (`docs/adr/`), des mesures (`docs/perf/`) et de ce qu'a appris la phase précédente. Mettre à jour les tâches, interfaces et tests, puis détailler les étapes (test qui échoue → code → test qui passe → commit) des tâches qui n'en ont pas encore.
2. **Les décisions marquées « choix de l'assistant »** sont présentées à l'auteur au début de la phase concernée. Il peut les accepter ou les remplacer. Les phases 2 à 6 n'ont pas eu de séance de conception : un court document de conception (`docs/superpowers/specs/`) est validé avec l'auteur avant de les exécuter.
3. **Tout changement de plan** fait l'objet d'un commit `plan(phaseN): <quoi> — <pourquoi>`. Si un changement remet en cause une décision déjà prise (ADR), un nouvel ADR remplace l'ancien au lieu de le réécrire.
4. **Le cahier des charges et la conception priment** sur les plans. En cas de contradiction, c'est le plan qui est corrigé.

## Architecture commune à toutes les phases

Ces conventions évitent que chaque phase réinvente sa structure. Elles se changent par ADR.

**Dépôt :**
```
crates/core/       absinthe-core : modèle App/Workspace/Window/Panel, registre, documents, Fs, persistance, terminaux, événements
crates/lsp/        absinthe-lsp     (Phase 2)
crates/dap/        absinthe-dap     (Phase 2)
crates/git/        absinthe-git     (Phase 3)
crates/project/    absinthe-project (Phase 3 : détection, dépendances, tâches, complétion du terminal)
crates/search/     absinthe-search  (Phase 3)
crates/agents/     absinthe-agents  (Phase 4)
crates/docker/     absinthe-docker  (Phase 5)
crates/db/         absinthe-db      (Phase 5)
crates/remote/     absinthe-remote  (Phase 5)
crates/plugins/    absinthe-plugins (Phase 6)
src-tauri/         application Tauri : seul endroit qui dépend de Tauri, branche les crates
ui/                React + Vite + Tailwind v4 + cscl-ui ; un dossier par domaine (workbench/, editor/, terminal/, files/, lsp/, git/, palette/, agents/, docker/, db/, remote/, plugins/)
docs/adr/          décisions d'architecture
docs/perf/         mesures par phase et par plateforme
```

**Règles :**
- Les crates `crates/*` ne dépendent pas de Tauri. Elles parlent à l'interface via le trait `absinthe_core::events::EventSink` (Phase 1, Task 2), implémenté dans `src-tauri`. Elles se testent donc sans fenêtre.
- Async : `tokio` (celui de Tauri). Aucun travail bloquant sur le thread principal ni dans une commande Tauri synchrone.
- Tout accès fichier du cœur passe par le trait `absinthe_core::fs::Fs` (Phase 1). C'est ce qui permet le développement distant en Phase 5 sans réécriture.
- Toute ressource longue (terminal, language server, session d'agent, connexion BDD/SSH) appartient au cœur, jamais à une fenêtre (architecture A de la conception).
- Secrets : crate `keyring` (Trousseau macOS, Gestionnaire d'identification Windows), jamais en clair (cahier §9). Introduit en Phase 4 (clés d'API des agents, secrets MCP), réutilisé ensuite.
- Toute modification de fichiers du projet, d'un manifeste ou d'un lockfile, ou toute commande système, est montrée à l'utilisateur et confirmée avant exécution (cahier §7, §11).
- Chaque phase se termine par : tests verts sur la CI Windows et macOS, mesures `docs/perf/` mises à jour, point de passage de l'auteur sur Mac.

## Écarts relevés dans le cahier des charges (choix de l'assistant)

- **Débogage (DAP)** : demandé (§2, §4.2) mais rattaché à aucune phase → placé à la fin de la **Phase 2**.
- **Recherche dans tout le projet et comparaison de fichiers** (§4.1) : rattachées à aucune phase → **Phase 3** (avec Git pour la comparaison).
- **Synchronisation des configurations** (§13, « à terme ») : hors de ces plans.
