# Phase 6 — Plugins, documentation, sécurité, optimisation, distribution : plan d'implémentation

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.
>
> **Statut : provisoire, sans séance de conception.** Avant exécution : courte conception validée par l'auteur, puis détail des étapes. Décisions *(choix de l'assistant)* à confirmer.

**Goal:** Ouvrir l'IDE aux plugins tiers (langages, outils, thèmes, panneaux, intégrations) avec permissions et isolation, documenter l'API, durcir la sécurité, optimiser, et livrer des installeurs Windows/macOS avec mises à jour automatiques, journaux, diagnostic et import/export des réglages.

**Architecture:** *(choix de l'assistant)* Trois niveaux de plugins, du plus sûr au plus puissant. Un même manifeste `absinthe-plugin.toml` les décrit tous.
1. **Contributions déclaratives**, sans code : thèmes, grammaires et configurations de langage, serveurs LSP/DAP (même format que `languages.toml` de la Phase 2), raccourcis, extraits de code, modèles de projet.
2. **Logique en WebAssembly** (composants WASM via `wasmtime`, interface décrite en WIT). Le plugin n'a accès qu'aux capacités déclarées et accordées : lire ou écrire des fichiers du projet, exécuter des commandes, réseau, documents, commandes de l'IDE. Isolation mémoire et limites de temps et de mémoire garanties par wasmtime.
3. **Panneaux d'interface** dans une `iframe` isolée (sandbox, CSP stricte), qui ne parle à l'IDE que par `postMessage` vers l'API du niveau 2, avec un kit de styles cscl-ui fourni.

*Alternative écartée :* des plugins Node/JS non isolés, comme les extensions VS Code. Plus simples, mais sans isolation réelle (cahier §10 : « Permissions et isolation »).
La distribution repose sur un **index statique** (JSON signé hébergé où l'auteur veut), une installation depuis un dossier local ou une URL git, et des mises à jour par comparaison de versions semver. Pas de marketplace (cahier §10).

**Tech Stack:** `wasmtime` (component model), `wit-bindgen`, `semver`, `minisign`/`ed25519` pour signer l'index, `tauri-plugin-updater`, bundler Tauri (NSIS/MSI, DMG), `tracing` + `tracing-appender`, mdBook.

**Spec:** cahier §10, §12, §13, §15.

## Global Constraints

- Un plugin ne peut rien faire hors de ses permissions accordées. Toute nouvelle permission demandée par une mise à jour du plugin doit être accordée à nouveau.
- Compatibilité : `engines.absinthe = "^X.Y"` dans le manifeste ; un plugin incompatible est désactivé avec un message, jamais chargé « pour voir ».
- Un plugin qui plante ou dépasse ses limites est désactivé pour la session, sans faire tomber l'IDE.
- Mises à jour de l'IDE signées avec la clé de l'updater Tauri (clé gratuite générée localement, obligatoire pour l'updater).
- **Signature de code Apple (Developer ID, notarisation) et Windows : hors périmètre pour le moment (décision de l'auteur).** Conséquence : sur macOS, première ouverture via clic droit > Ouvrir (ou `xattr -dr com.apple.quarantine`) ; sous Windows, avertissement SmartScreen. À reconsidérer si l'IDE est distribué au-delà de l'auteur et de CoreSys.
- Journaux sans secrets ; le paquet de diagnostic est relu par l'utilisateur avant envoi (il n'est jamais envoyé automatiquement).

## Review Focus

1. **Plugin malveillant qui tente d'accéder à `~/.ssh` ou au réseau sans permission** → refusé et signalé. → test `plugins::denied_capability_is_blocked_and_logged` (Task 2).
2. **Plugin en boucle infinie** → interrompu par la limite de « carburant » ou d'époque wasmtime, IDE réactif. → test `plugins::runaway_plugin_is_interrupted` (Task 2).
3. **Mise à jour de l'IDE interrompue** (coupure réseau, batterie) → l'ancienne version reste fonctionnelle. → vérification manuelle documentée (Task 5).
4. **Import de réglages d'une version plus ancienne ou corrompus** → migration ou refus clair, réglages actuels conservés. → test `settings::import_old_version_migrates`, `settings::import_corrupt_keeps_current` (Task 6).
5. **Deux plugins qui déclarent le même raccourci ou le même langage** → conflit affiché, priorité explicite à l'utilisateur. → test `plugins::conflicting_contributions_reported` (Task 1).

---

### Task 1: Manifeste et contributions déclaratives (crate `absinthe-plugins`)
**Interfaces :** `PluginManifest { id, name, version: semver::Version, engines, permissions: Vec<Permission>, contributes: Contributions { themes, languages, servers, keybindings, snippets, commands, panels }, wasm: Option<PathBuf>, dependencies: BTreeMap<String, VersionReq> }`.
- [ ] Chargement, validation, résolution des dépendances entre plugins, activation/désactivation par plugin et par projet.
- [ ] Réécrire les thèmes et langages intégrés comme **plugins déclaratifs internes** : l'API est ainsi utilisée par l'IDE lui-même.
- [ ] Tests : `manifest::rejects_incompatible_engine`, `deps::missing_dependency_disables_plugin`, `plugins::conflicting_contributions_reported`.

### Task 2: Hôte WebAssembly
- [ ] Interface WIT `absinthe:plugin@1` : `activate`, commandes, événements (document ouvert/enregistré, projet ouvert), accès filtré aux documents, au système de fichiers du projet, aux processus et au réseau selon les permissions.
- [ ] Limites : mémoire, temps (époques wasmtime), journal des appels refusés.
- [ ] Tests : `plugins::denied_capability_is_blocked_and_logged`, `plugins::runaway_plugin_is_interrupted`, `plugins::granted_fs_read_limited_to_project`.

### Task 3: Panneaux de plugins
- [ ] `iframe` sandbox dans un panneau dockview (déplaçable et détachable comme les autres), pont `postMessage` → hôte WASM, feuille de styles cscl-ui fournie, CSP sans accès réseau sauf permission.

### Task 4: Distribution des plugins
- [ ] Installation depuis un dossier, une URL git ou un index statique signé ; mises à jour (semver, nouvelle permission = nouvel accord) ; écran « Plugins » (installés, mises à jour, permissions accordées, désinstallation).
- [ ] Exemple officiel : un plugin de chaque niveau dans `examples/plugins/`, construit et testé sur la CI.

### Task 5: Packaging et mises à jour de l'IDE
- [ ] Bundles : Windows NSIS (installation par utilisateur) + MSI ; macOS DMG universel (Apple Silicon + Intel si la CI le permet). Non signés pour le moment (voir Global Constraints).
- [ ] `tauri-plugin-updater` (canal stable + bêta, publication via GitHub Releases ou hébergement de l'auteur), numéros de version et notes de version.
- [ ] Vérifier une mise à jour interrompue sur chaque plateforme (procédure dans `docs/checklists/phase6.md`).

### Task 6: Journaux, diagnostic, réglages
- [ ] `tracing` vers des fichiers tournants (`<app_log_dir>`), niveau réglable, commande « Ouvrir les journaux » ; gestion des paniques Rust et des erreurs JS (rapport local) ; paquet de diagnostic (versions, OS, journaux récents expurgés, plugins actifs) relu avant tout partage.
- [ ] Import/export des réglages (réglages, raccourcis, thèmes, liste des plugins), avec numéro de version et migrations.
- [ ] Tests : `settings::import_old_version_migrates`, `settings::import_corrupt_keeps_current`, `logs::secrets_are_redacted`.

### Task 7: Sécurité
- [ ] Revue complète : capacités Tauri par fenêtre (aucune commande inutile exposée aux vues), CSP de l'interface, validation des entrées de toutes les commandes (chemins hors projet, injections de commandes dans les tâches), stockage des secrets, permissions des agents et des plugins. Utiliser la compétence `security-audit` ; corriger, puis consigner le résultat dans `docs/security/`.

### Task 8: Optimisation et documentation
- [ ] Passe de performance contre tous les budgets (démarrage, mémoire au repos et avec LSP/agents sur le Mac 8 Go, latences) ; correction des régressions ; budgets finaux dans `docs/perf/`.
- [ ] Documentation : guide utilisateur, API de plugins (mdBook, généré en partie depuis le WIT), ADR à jour.
