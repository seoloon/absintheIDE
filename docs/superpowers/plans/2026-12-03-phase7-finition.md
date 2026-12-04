# Phase 7 — Finition : fidélité au design, complétion, fluidité : plan d'implémentation

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.
>
> **Statut : provisoire, sans séance de conception.** Ajoutée le 2026-12-03 à la demande de l'auteur : « prévois une phase
> entière de peaufinage : écarts maquette / interface réelle, autocomplétion la plus complète et fiable, UX hyper
> fluide… pour vraiment terminer l'app ». Avant exécution : courte conception validée par l'auteur, puis détail des
> étapes. Une tâche de cette phase peut être avancée plus tôt si un manque gêne l'auteur au quotidien.

**Goal:** Transformer un IDE fonctionnel en IDE fini : chaque écran conforme aux maquettes, une complétion aussi complète
et fiable que VS Code / JetBrains pour les langages visés, une interface fluide et cohérente partout, et plus aucune
dette « mineure » reportée par les phases précédentes.

**Spec:** cahier des charges (en entier) ; `docs/design/jet-*` ; budgets `docs/adr/0006-budgets-de-performance.md` ;
registres des phases (`.superpowers/sdd/*/progress.md`, lignes `minor (deferred)`).

## Global Constraints

- Fidélité : méthode `HANDOFF.md` (« Fidélité au design ») sur **chaque** écran des jets, clair et sombre, à 1440×900 et
  à la taille minimale ; tout écart corrigé ou justifié par écrit. Les écrans sans maquette (Réglages, Modules, Cargo,
  Routes, Sortie, Problèmes…) sont soit maquettés par un nouveau jet Claude Design, soit alignés sur les règles du jet
  le plus proche — décision de l'auteur au début de la phase.
- Aucune régression des budgets de l'ADR 0006 ; chaque amélioration de fluidité est mesurée avant / après.
- Tout ce qui est ajouté garde les règles de toutes les phases : entrée visible + raccourci (AZERTY), menus contextuels
  cscl-ui avec touches, textes en français, rien d'installé sans accord hors des modules livrés.

## Task 1: Audit de fidélité et corrections
- [ ] Captures comparées de tous les écrans (jet-01 : Main, Agents, Data, Git, Palette, Welcome, clair/sombre) → liste
  d'écarts par écran dans `docs/checklists/phase7-fidelite.md`, corrigés un à un.
- [ ] Inventaire et refonte de **tous les éléments de bibliothèques encore bruts** (signalé par l'auteur le 2026-12-03 :
  panneau Rechercher / Remplacer de CodeMirror sur `Ctrl/Cmd+F`, boutons et cases non stylés) : recherche et
  remplacement, aller à la ligne, listes de complétion, info-bulles, panneaux et boîtes de CodeMirror, menus et
  barres de dockview, éléments de xterm — chacun redessiné avec cscl-ui (textes en français, raccourcis en touches,
  clair et sombre), maquetté d'abord si aucun jet ne le couvre.
- [ ] Composants locaux qui contournent cscl-ui (ex. `ui/src/lib/Segmented.tsx`, patch `shortcut` des menus) : reportés
  dans cscl-ui (dépôt de l'auteur, avec son accord) puis retirés d'ici.

## Task 1b: Marque et éditeur : Seoloon, pas CoreSys
Demande de l'auteur (2026-12-03) : AbsintheIDE est développé et édité par **Seoloon**, pas par CoreSys (le jet de design
l'a supposé à tort). Retirer toute trace de CoreSys et mentionner Seoloon.
- [ ] Inventaire (`git grep -i coresys`, au 2026-12-03 : ~40 fichiers) : identifiant d'application
  `dev.coresys.absinthe` (`src-tauri/tauri.conf.json`, et l'instance de vérification `dev.coresys.absinthe.verify`),
  pages de marque et écrans du jet-01 (Welcome, Git, Brand-*), jetons `absinthe-theme.css`, cahier des charges, ADR,
  plans, spécifications, scripts de mesure, spike de la phase 0, textes de l'interface (À propos, Bienvenue,
  métadonnées de l'installateur : éditeur, copyright).
- [ ] *(Déplacé en Phase 6 Task 1, choix de l'assistant : identifiant définitif avant le premier installateur.)* Nouvel identifiant **`com.seoloon.absinthe`** (décision de l'auteur, 2026-12-03) **avec migration** : au premier lancement, reprendre
  réglages, dispositions, projets récents et modules mis à jour de l'ancien dossier de données ; test de migration.
- [ ] Mentions « Seoloon » : métadonnées de l'installateur (éditeur), « À propos », licence et en-têtes si besoin.
- [x] `@coresys/cscl-ui` est **gardé tel quel** (décision de l'auteur, 2026-12-03 : CSCL est open source).
- [ ] Les documents historiques (registres, comptes rendus) peuvent garder le mot ; le produit livré et sa
  documentation, non.

## Task 2: Complétion complète et fiable
- [ ] Corpus de scénarios par langage (Rust, TS/TSX, JS, HTML avec `<script>`/`<style>`, CSS/Tailwind, JSON, TOML, Slint)
  avec le résultat attendu ; test automatique qui rejoue chaque scénario contre les serveurs livrés et mesure la latence.
- [ ] Manques connus à combler : TypeScript du projet trouvé dans un sous-dossier (monorepo pnpm : `ui/` utilise le TS
  livré) ; bibliothèques DOM absentes dans `<script>` du serveur HTML ; schémas JSON / TOML (`package.json`,
  `tsconfig.json`, `Cargo.toml`, `.eslintrc`…) pour complétion et survol ; imports automatiques et extraits
  (snippets) partout où le serveur les propose ; classement et fusion des listes multi-serveurs (doublons, ordre) ;
  documentation de l'élément sélectionné.
- [ ] Complétion « au-delà des serveurs » si l'auteur la veut : chemins de fichiers dans les chaînes, mots du document.

## Task 3: Fluidité et cohérence de l'interface
- [ ] États vides, chargements et erreurs homogènes sur tous les panneaux ; focus clavier et navigation au clavier
  partout ; transitions et animations sobres et cohérentes (cscl-ui) ; aucun scintillement à la restauration d'une
  disposition, au redimensionnement ou au changement de thème.
- [ ] Mesures de démarrage, d'ouverture de projet, de frappe et de défilement comparées à l'ADR 0006.

## Task 4: Dette reportée
- [ ] Reprendre toutes les lignes `minor (deferred)` des registres des phases 2 à 6 (et `shortcut:` du code, skill
  `ponytail-debt`) : corriger, ou fermer avec une décision écrite.

## Task 4b: Parcours complet de l'app par l'assistant
Demande de l'auteur (2026-12-04) : avant son propre passage, l'assistant parcourt **toute** l'app, visuellement et
fonctionnellement, et corrige ce qu'il trouve.
- [ ] Liste des parcours tirée du cahier des charges et des listes de vérification des phases 1 à 6
  (`docs/checklists/`) : chaque écran, panneau, menu (barre, contextuels), boîte de dialogue, raccourci (AZERTY) et
  réglage ; projets de test réels (Rust/Tauri, Next/pnpm, Slint, uv, sans Git, dépôt en conflit, projet restreint).
- [ ] Parcours dans une instance isolée pilotée par CDP (méthode `HANDOFF.md`) : chaque parcours joué de bout en bout,
  capture à 1440×900 et à la taille minimale, clair et sombre, console sans erreur ; chaque défaut (visuel, texte,
  comportement, lenteur) consigné dans `docs/checklists/phase7-parcours.md` puis corrigé et rejoué.
- [ ] Limites dites par écrit : la souris réelle (glisser-déposer entre fenêtres, survols) et macOS restent au passage
  de l'auteur (Task 5).

## Task 5: Point de passage final
- [ ] Liste de vérification complète de l'app (Windows + Mac 8 Go) par l'auteur ; corrections ; version 1.0.
