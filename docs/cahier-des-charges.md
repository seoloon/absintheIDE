# Cahier des charges — IDE nouvelle génération

## 1. Vision du projet

Développer un IDE desktop moderne, rapide, léger, performant et hautement personnalisable, pensé prioritairement pour le développement Rust, notamment Rust/Tauri et Rust/Slint, mais également pour le développement web (Next.js, React, TypeScript, JavaScript, etc.).

L'objectif est de réunir dans un seul environnement les fonctionnalités essentielles des meilleurs IDE actuels, notamment JetBrains, Visual Studio Code et Zed, tout en proposant une expérience utilisateur plus cohérente, personnalisable et adaptée aux workflows modernes de développement.

L'IDE doit être polyvalent : aucun langage ne doit être exclu, même si certaines technologies bénéficient d'une intégration beaucoup plus poussée que d'autres.

Il doit être conçu pour évoluer vers une plateforme extensible, permettant à terme à des développeurs tiers de concevoir et distribuer leurs propres plugins.

## 2. Stack et architecture

Technologies envisagées :

- **Backend / Core :** Rust.
- **Interface graphique :** Slint ou Tauri, à déterminer après étude de faisabilité.
- **Design system :** dernière version de la bibliothèque de composants cscl-ui.
  https://github.com/coresys-dev/cscl-ui
- **Éditeur de code :** étudier Monaco Editor, CodeMirror ou une solution existante adaptée.
- **Language intelligence :** Language Server Protocol (LSP).
- **Debugging :** Debug Adapter Protocol (DAP).
- **Version Control :** Git.
- **Extensibilité :** architecture modulaire avec API de plugins.

VS Code / Code - OSS peut être étudié comme base technique, mais il ne faut pas présumer que son Workbench est directement compatible avec une interface Slint ou cscl-ui.

Avant toute implémentation importante, réaliser une étude comparative des architectures possibles, de leurs contraintes, de leurs performances et de leur compatibilité avec les technologies retenues.

Privilégier la réutilisation de composants et de technologies éprouvés plutôt que de réinventer inutilement des systèmes déjà existants.

## 3. Interface et expérience utilisateur

### 3.1 Design

- Interface inspirée de l'ergonomie et des conventions de JetBrains IDE.
- Design moderne, sobre, professionnel et cohérent.
- Utilisation de cscl-ui comme référence visuelle et composant principal si l'architecture le permet.
- Support des thèmes clair et sombre.
- Personnalisation des couleurs, de la typographie et de la densité de l'interface.
- Animations discrètes, fluides et performantes.
- Hiérarchie visuelle claire, sans surcharge fonctionnelle.

### 3.2 Système de panneaux et de fenêtres

Développer un véritable système de docking avancé, inspiré notamment d'Adobe Premiere Pro.

L'utilisateur doit pouvoir :

- Déplacer librement les panneaux.
- Ancrer les panneaux sur différentes zones.
- Créer des groupes de panneaux et des onglets.
- Diviser l'espace de travail horizontalement et verticalement.
- Redimensionner librement les zones.
- Détacher des panneaux dans des fenêtres indépendantes.
- Sauvegarder et restaurer plusieurs configurations d'espace de travail.
- Réinitialiser facilement la disposition.

Le système doit être responsive et s'adapter proprement aux différentes résolutions et tailles d'écran.

### 3.3 Multimoniteur

Prendre en charge nativement les configurations à plusieurs écrans.

Pouvoir notamment :

- Détacher l'éditeur de code sur un second écran.
- Déplacer le terminal, les agents IA ou les outils de debugging sur un autre écran.
- Conserver des fenêtres indépendantes et synchronisées.
- Restaurer automatiquement la disposition des fenêtres.
- Gérer correctement les changements de résolution et de moniteur.

L'expérience multimoniteur doit être une fonctionnalité fondamentale de l'IDE, pas une simple possibilité d'ouvrir deux fenêtres.

## 4. Éditeur de code et intelligence des langages

### 4.1 Éditeur

- Coloration syntaxique complète.
- Autocomplétion contextuelle en temps réel.
- Suggestions de typage et inférence.
- Détection et signalement des erreurs.
- Diagnostics et avertissements.
- Go to Definition et Find References.
- Rename Symbol et refactorisations.
- Code Actions et Quick Fixes.
- Documentation contextuelle.
- Formatage automatique.
- Recherche avancée dans les fichiers et projets.
- Gestion avancée des onglets et des groupes d'éditeurs.
- Comparaison de fichiers et affichage des différences.

Les fonctionnalités intelligentes doivent s'appuyer prioritairement sur les language servers et les outils natifs des écosystèmes concernés.

### 4.2 Langages prioritaires

**Rust**
- rust-analyzer.
- Cargo.
- Clippy.
- rustfmt.
- Gestion des crates et dépendances.
- Tests et benchmarks.
- Debugging.

**Tauri**
- Support des projets Tauri.
- Exécution des commandes de développement et de build.
- Gestion de la configuration et des permissions.
- Inspection des processus et logs.
- Workflow Rust + frontend.

**Slint**
- Support des fichiers `.slint`.
- Autocomplétion et diagnostics.
- Navigation entre Rust et Slint.
- Live Preview.
- Outils de compilation et de validation.

**Web Development**
- TypeScript et JavaScript.
- Next.js.
- React.
- HTML et CSS.
- Tailwind CSS.
- ESLint et Prettier.
- npm, pnpm, yarn et bun.
- Gestion des serveurs de développement.
- Navigation dans les routes et composants.

**Autres langages**

Permettre l'ajout de n'importe quel langage compatible avec un language server ou une intégration adaptée, sans imposer de dépendance à un écosystème particulier.

## 5. Intégration des agents IA

Développer une véritable couche d'intégration dédiée aux agents de développement.

Agents à prendre en charge :

- Claude Code.
- OpenAI Codex.
- OpenCode.
- Autres agents compatibles ou intégrables.

Fonctionnalités attendues :

- Détection et configuration des agents installés.
- Installation et mise à jour assistées.
- Gestion de plusieurs sessions simultanées.
- Gestion des sessions indépendamment des fenêtres.
- Interface de conversation intégrée.
- Visualisation des modifications réalisées.
- Diff interactif avec acceptation ou rejet des modifications.
- Accès contrôlé au contexte du projet.
- Gestion des permissions et des confirmations d'actions.
- Support des serveurs MCP.
- Gestion des tâches confiées aux agents.
- Possibilité de suivre plusieurs agents travaillant sur différents projets.

Créer une architecture d'adaptateurs permettant d'intégrer facilement de nouveaux agents sans modifier le cœur de l'application.

Ne pas enfermer l'intégration dans une seule API propriétaire : privilégier les interfaces CLI, SDK et protocoles officiellement supportés par chaque agent.

## 6. Version Control

Intégration avancée de Git.

- Gestion des dépôts.
- Branches et commits.
- Historique et visualisation des changements.
- Stage / Unstage.
- Diff interactif.
- Gestion des conflits.
- Pull, Push et Fetch.
- Gestion des remotes.
- Gestion des stash.
- Git Worktrees.
- Intégration GitHub et autres plateformes de forge lorsque disponible.

L'interface Git doit être accessible sans avoir à constamment passer par le terminal.

## 7. Gestion des dépendances et environnements

Détection automatique des technologies et gestionnaires de paquets présents dans les projets.

Prise en charge notamment de :

- Cargo.
- npm.
- pnpm.
- yarn.
- bun.
- pip / uv.
- Autres gestionnaires extensibles.

Afficher clairement les dépendances, leurs versions, les mises à jour disponibles et les problèmes éventuels.

Faciliter l'installation, la mise à jour et la suppression des dépendances, tout en conservant le contrôle de l'utilisateur sur les modifications apportées aux projets.

Ne jamais effectuer silencieusement des modifications potentiellement destructrices dans les manifestes ou lockfiles.

## 8. Bases de données et Docker

Développer un espace dédié aux bases de données et aux environnements de développement.

### Bases de données

- Connexion à des bases locales et distantes.
- PostgreSQL.
- MySQL / MariaDB.
- SQLite.
- Redis.
- Autres moteurs via des adaptateurs.

Fonctionnalités :

- Explorateur de bases et de tables.
- Visualisation des schémas.
- Éditeur SQL.
- Exécution des requêtes.
- Affichage des résultats.
- Gestion des connexions et identifiants.
- Historique des requêtes.

### Environnements de test

Proposer la création rapide de bases de données temporaires ou persistantes pour les projets de développement.

Pouvoir notamment provisionner des bases via Docker, avec configuration automatique des ports, identifiants, volumes et variables d'environnement.

### Docker

- Détection de Docker.
- Gestion des conteneurs.
- Gestion des images.
- Gestion des volumes et réseaux.
- Visualisation des logs.
- Support Docker Compose.
- Lancement et arrêt des environnements de développement.

## 9. SSH et développement distant

Développer un système de connexion distante complet.

- Gestion des profils SSH.
- Authentification par clé et agents SSH.
- Gestion sécurisée des identifiants.
- Connexion à des serveurs distants.
- Navigation et édition de fichiers distants.
- Terminal distant.
- Exécution des commandes à distance.
- Gestion des processus.
- Exécution des language servers sur la machine distante lorsque nécessaire.
- Support des environnements de développement distants.

L'expérience doit rester aussi proche que possible d'un développement local.

Les clés privées, tokens et autres secrets ne doivent jamais être stockés en clair.

## 10. Système de plugins et extensibilité

Préparer dès la conception une architecture modulaire permettant l'ajout de fonctionnalités tierces.

Prévoir :

- API de plugins documentée.
- Manifestes et métadonnées.
- Gestion des dépendances.
- Activation et désactivation.
- Permissions et isolation des plugins.
- Gestion des versions et compatibilités.
- Système de distribution et de mise à jour.
- Possibilité d'ajouter des langages, outils, thèmes, panneaux et intégrations.

Ne pas développer immédiatement une marketplace complète, mais concevoir les fondations nécessaires pour permettre son arrivée ultérieure.

## 11. Workflow et productivité

L'IDE doit anticiper les besoins du développeur et réduire au maximum les manipulations inutiles.

### Command Palette

Créer une palette de commandes centrale, accessible par `Ctrl/Cmd + K`, inspirée de DRIFT.

Elle doit permettre :
- Lancement de commandes.
- Recherche de fichiers.
- Ouverture de projets.
- Changement d'environnement.
- Exécution de scripts.
- Accès aux agents.
- Recherche de fonctionnalités.
- Actions contextuelles.

### Quick Actions

Proposer des actions intelligentes en fonction du contexte actuel : fichier, langage, sélection, projet, erreur ou tâche en cours.

### Détection intelligente

Analyser le projet ouvert afin d'identifier :

- Le langage et les frameworks.
- Le gestionnaire de paquets.
- Les dépendances.
- Les outils de compilation.
- Les configurations.
- Les scripts disponibles.
- Les services et bases de données nécessaires.
- Les outils de développement recommandés.

Proposer automatiquement un environnement de travail adapté et les optimisations pertinentes.

Ne pas modifier automatiquement les configurations système ou les fichiers du projet sans autorisation.

### Raccourcis

- Raccourcis entièrement personnalisables.
- Support des conventions Windows, macOS et Linux.
- Navigation rapide entre les fichiers et panneaux.
- Quick Actions contextuelles.
- Recherche universelle.

## 12. Performance et qualité

La performance constitue une priorité fondamentale.

- Démarrage rapide.
- Faible consommation mémoire au repos.
- Indexation incrémentale et asynchrone.
- Chargement à la demande des fonctionnalités.
- Gestion efficace des processus externes.
- Aucune opération bloquante sur le thread UI.
- Gestion des gros dépôts.
- Limitation des traitements inutiles.
- Architecture robuste et modulaire.
- Gestion propre des erreurs et des crashs.
- Persistance fiable des sessions et configurations.

Les performances doivent être mesurées et vérifiées régulièrement plutôt que simplement revendiquées.

## 13. Plateformes et distribution

Prévoir une architecture multiplateforme :

- Windows.
- macOS (Apple Silicon et Intel si possible).
- Linux.

**Windows et macOS sont des cibles obligatoires dès la Phase 1** : l'application doit compiler, fonctionner et être testée sur les deux à chaque phase. Toute technologie retenue (interface, éditeur, terminal, docking, multimoniteur) doit être validée sur ces deux plateformes. Linux reste prévu, sans être bloquant.

Prévoir également :

- Installateur.
- Mises à jour automatiques.
- Gestion des versions.
- Logs et diagnostic.
- Import/export des paramètres.
- Synchronisation des configurations à terme.

## 14. Méthodologie de développement

Le projet doit être développé progressivement, sans tenter d'implémenter toutes les fonctionnalités simultanément.

**Phase 0 — Architecture**
- Étude des différentes architectures possibles.
- Vérification de la compatibilité des technologies.
- Étude de cscl-ui.
- Choix du moteur d'édition.
- Définition des interfaces entre les modules.
- Prototype technique des composants critiques.

**Phase 1 — Fondations**
- Application desktop fonctionnelle.
- Interface principale.
- Système de fenêtres et de panneaux.
- Gestion des projets.
- Éditeur de code.
- Terminal intégré.

**Phase 2 — Intelligence**
- Architecture LSP.
- Rust / Cargo / rust-analyzer.
- TypeScript / Next.js.
- Slint.
- Diagnostics, autocomplétion et navigation.

**Phase 3 — Productivité**
- Git.
- Command Palette.
- Quick Actions.
- Gestion des dépendances.
- Profils de projets.

**Phase 4 — Agents IA**
- Architecture d'adaptateurs.
- Claude Code.
- Codex.
- OpenCode.
- Gestion des sessions et des modifications.

**Phase 5 — Outils avancés**
- Docker.
- Bases de données.
- SSH.
- Développement distant.

**Phase 6 — Extensibilité et finition**
- API de plugins.
- Documentation.
- Sécurité.
- Optimisations.
- Packaging et mises à jour.

Chaque phase doit aboutir à une application compilable, fonctionnelle et testable sur Windows et macOS.

## 15. Principes de développement

- Privilégier une architecture propre et modulaire.
- Ne pas réinventer les standards existants.
- Éviter les dépendances inutiles.
- Ne pas sacrifier la maintenabilité à la rapidité de développement.
- Documenter les interfaces et les décisions architecturales.
- Tester les fonctionnalités réellement implémentées.
- Éviter les fonctionnalités fictives ou les interfaces simplement décoratives.
- Chaque élément visible de l'interface doit correspondre à une fonctionnalité opérationnelle, ou être clairement identifié comme expérimental.

**Objectif final :** créer un environnement de développement unifié, intelligent, personnalisable et performant, capable de remplacer au quotidien plusieurs IDE spécialisés, sans enfermer le développeur dans un écosystème ou un langage particulier.