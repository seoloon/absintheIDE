# AbsintheIDE — Conception Phase 2 (intelligence : LSP, Rust/Cargo, TypeScript/Next.js, Slint, débogage)

Date : 2026-12-02 · Références : `CAHIER_DES_CHARGES.md` §2, §4, §12, §15 · ADR 0002, 0003, 0006, **0007**

> **Statut : rédigée par l'assistant pendant l'absence de l'auteur, à valider par l'auteur — les décisions marquées
> « choix de l'assistant » peuvent être changées.** Les autres découlent du cahier, des ADR ou d'une vérification faite
> (code de `@codemirror/lsp-client` 6.3.1 lu, binaire rust-analyzer réel lancé).

## 1. Objectifs, non-objectifs, anti-objectifs

**Objectifs** (cahier §4.1, §4.2) : diagnostics, complétion, survol (documentation), aide à la signature, aller à la
définition / implémentation / type, références, renommage, actions de code et corrections rapides, formatage, pour
Rust (rust-analyzer), TypeScript/JavaScript/React/Next.js, HTML, CSS, Tailwind, JSON, ESLint, TOML, Slint ; tâches
Cargo (build, run, test, bench, clippy, fmt) avec diagnostics dans « Problèmes » ; navigation des routes Next.js ;
aperçu Slint ; débogage Rust et Node (DAP) ; tout autre langage par simple déclaration dans `languages.toml`.

**Non-objectifs** : coloration sémantique (les grammaires Lezer suffisent ; *choix de l'assistant*) ; compatibilité
avec les extensions VS Code ; installation silencieuse d'un outil système (chaîne Rust, etc.) ; gestion des crates/dépendances (Phase 3) ;
serveurs LSP distants (Phase 5 : l'architecture le permet, voir §2) ; Linux.

**Anti-objectifs** (échec même si « ça marche ») : un serveur lancé par fenêtre (mémoire doublée) ; un serveur démarré
à la racine du disque ou hors du projet ; une complétion ou une modification appliquée au mauvais endroit après une
frappe (réponse périmée) ; un renommage qui ne modifie qu'une partie des fichiers ; un outil système installé sans accord ;
un serveur qui plante en boucle sans fin ; un appel bloquant ou un verrou du cœur tenu pendant une attente.

## 2. Architecture : le cœur est le seul client LSP (ADR 0007)

- **Un processus par (serveur, racine)**, détenu par le cœur (crate `absinthe-lsp`, sans Tauri), jamais par une
  fenêtre (ADR 0002). Toutes les fenêtres d'un projet le partagent.
- **Multiplexeur** : chaque fenêtre a un `LSPClient` de `@codemirror/lsp-client` par canal, avec un `Transport`
  Tauri (commande `lsp_send`, événement cœur `lspMessage`). Le cœur :
  - répond lui-même à `initialize` avec les capacités déjà obtenues du serveur (ou dès qu'elles arrivent) ;
  - renumérote les requêtes (identifiant serveur unique → fenêtre + identifiant d'origine), y compris `$/cancelRequest` ;
  - ignore `initialized`, `shutdown`, `exit` et **tous les `didOpen`/`didChange`/`didSave`/`didClose` des fenêtres** :
    c'est lui qui les envoie, car il détient les documents (§4) ;
  - diffuse les notifications du serveur (diagnostics, progression, messages) à toutes les fenêtres ;
  - répond lui-même aux requêtes du serveur (`workspace/configuration` depuis `languages.toml`,
    `window/workDoneProgress/create`, `client/registerCapability`, `workspace/workspaceFolders`) ; `workspace/applyEdit`
    est appliqué par le cœur à ses documents (Task 4).
- **Vérifié dans le code de `@codemirror/lsp-client` 6.3.1** (lu dans le paquet npm) :
  - le `Transport` est une interface de 3 méthodes sur des chaînes JSON (`send`, `subscribe`, `unsubscribe`) : un
    transport Tauri fait ~30 lignes ;
  - le `Workspace` est remplaçable : un `CoreWorkspace` n'envoie ni `didOpen` ni `didChange` (le cœur s'en charge),
    accepte plusieurs vues du même fichier, et ouvre les fichiers via le cœur (`displayFile` → `open_file`) ;
  - les positions sont des décalages CodeMirror, donc **UTF-16** (`pos.ts`) ; aucune négociation d'encodage ;
  - **une seule extension LSP par vue** (facette `viewPlugin` dédoublonnée) : une vue ne parle qu'à un client. Pour un
    `.tsx` (vtsls + Tailwind + ESLint), le cœur expose donc à la vue **un canal** qui agrège plusieurs serveurs
    (Task 7) : complétions et actions de code fusionnées, diagnostics fusionnés par fichier, le reste au premier
    serveur capable dans l'ordre de `languages.toml`. Le nom du canal est opaque pour l'interface ;
  - le renommage de la bibliothèque n'applique que les fichiers ouverts dans la fenêtre et ignore `documentChanges`,
    et il n'y a ni actions de code ni indices en ligne : ces trois fonctions sont écrites dans AbsintheIDE, avec
    application des `WorkspaceEdit` **par le cœur** (tous les fichiers, versions vérifiées) (Task 4) ;
  - la bibliothèque rejette les diagnostics dont la `version` diffère de la sienne : le cœur retire la `version`
    après avoir lui-même écarté les diagnostics périmés (§4).
- **Alternative écartée** : un client LSP par fenêtre (deux `didOpen` du même fichier au même serveur, mémoire
  doublée sur le Mac 8 Go, état perdu à la fermeture de la fenêtre).
- **Distant (Phase 5)** : le cœur lance les serveurs via un trait `Launcher` (processus local aujourd'hui) ; un
  lanceur SSH s'y branchera sans toucher au multiplexeur.

## 3. Cycle de vie des serveurs

- **Démarrage paresseux** : à l'ouverture du premier document d'un langage, si une racine est trouvée (§5).
- **Redémarrage borné** : un serveur qui s'arrête après avoir été initialisé est relancé, **au plus 3 fois en 3 min**,
  puis marqué « En échec » avec un bouton « Redémarrer » et son journal. À chaque relance le cœur renvoie `didOpen`
  pour les documents ouverts (texte courant) ; les requêtes en cours des fenêtres reçoivent une erreur.
- **Échec au premier lancement** (programme absent, ou qui quitte avant de répondre à `initialize`, comme le
  proxy `rust-analyzer` de rustup quand le composant n'est pas installé — constaté sur cette machine) : pas de
  relance, état « En échec » avec la fin du journal d'erreurs et la commande d'installation (§7).
- **Arrêt après inactivité** : sans document ouvert depuis **10 min** (*choix de l'assistant*), `shutdown` + `exit`,
  état « Arrêté ». Il redémarre seul au prochain document.
- **Journal** : la sortie d'erreur de chaque serveur va dans un tampon circulaire (256 Kio) et `window/logMessage`
  aussi ; panneau du bas « Sortie » (maquette jet-01 : onglets *Problèmes*, *Cargo*, *Sortie*) avec un sélecteur de
  serveur.
- **Fermeture de l'application ou du projet** : `shutdown` + `exit` avec délai de 2 s, puis arrêt forcé.
- Sous Windows, processus lancés sans fenêtre console (`CREATE_NO_WINDOW`).

## 4. Documents → serveur (le cœur détient documents et versions)

- `didOpen` quand un document du langage est ouvert dans le cœur (n'importe quelle fenêtre), avec la **version collab
  du document** comme version LSP ; `didClose` quand le cœur ferme le document ; `didSave` après un enregistrement.
- `didChange` est **dérivé des mises à jour collab acceptées** par le cœur : chaque `ChangeSet` CodeMirror est converti
  en changements LSP **incrémentaux** (plages ligne/caractère UTF-16 calculées sur le rope au fil de l'application),
  ou texte complet si le serveur ne gère que la synchronisation complète. Le cœur garde une copie du rope (partage de
  blocs avec le document, coût négligeable) pour renvoyer le texte après un redémarrage.
- **Ordre des messages** : avant d'envoyer une requête, le transport de la fenêtre attend que ses modifications locales
  aient été acceptées par le cœur (`flush` de `coreCollab`) ; comme le cœur envoie le `didChange` au serveur au moment
  où il accepte la mise à jour, le serveur reçoit toujours le changement avant la requête.
- **Réponse périmée** : le cœur note la version du document au moment de transmettre une requête qui porte un
  `textDocument` ; si le document a changé avant la réponse, la fenêtre reçoit l'erreur `ContentModified` (-32801) au
  lieu du résultat (pas de complétion ni de formatage au mauvais endroit ; la bibliothèque redemande à la frappe).
- **Diagnostics périmés** : un `publishDiagnostics` dont la version est antérieure à celle du document est écarté (le
  serveur en publiera un nouveau) ; sinon la version est retirée et l'URI normalisée avant diffusion.
- **URI** : `file:///D:/dossier/a%20b.rs` ; les URI reçues des serveurs sont normalisées (lettre de lecteur en
  majuscule, `%3A`) avant comparaison — vtsls et VS Code écrivent `file:///d%3A/…`.

## 5. Racine d'un serveur

- Jamais hors du projet ouvert : un fichier hors de la racine du projet ne démarre aucun serveur.
- Chaque serveur déclare `root_markers` (fichiers, éventuellement avec un contenu requis, ex. `package.json` qui
  contient `"tailwindcss"`) : la racine est le dossier le plus proche du fichier qui en contient un, sans dépasser la
  racine du projet. **Aucun marqueur → aucun serveur** (c'est aussi ce qui n'active ESLint que si le projet a une
  configuration ESLint). Liste vide → racine du projet (serveurs « fichier seul » : CSS, HTML, JSON, TOML).
- **Monorepo** : `workspace_markers` (ex. `Cargo.toml` contenant `[workspace]`, `pnpm-workspace.yaml`) — le plus haut
  dossier, entre la racine trouvée et celle du projet, qui en contient un devient la racine. Un serveur par racine,
  pas un par fichier ni par crate.
  *Raccourci assumé :* les `members`/`exclude` de Cargo ne sont pas lus (un projet Cargo indépendant imbriqué dans un
  workspace est rattaché au workspace).

## 6. `languages.toml` (sans recompiler)

Défauts embarqués dans le binaire (`include_str!`) + fichier utilisateur `<config>/languages.toml`. Un `[[server]]`
ou `[[language]]` utilisateur de même `id` **remplace** le défaut ; `enabled = false` désactive ; un fichier
invalide est signalé (Sortie + notification) et les défauts restent actifs. Pas de fichier par projet en Phase 2 : il
permettrait à un dépôt cloné de lancer une commande arbitraire à l'ouverture (*choix de l'assistant*, sécurité).

```toml
[[language]]
id = "rust"
extensions = ["rs"]

[[server]]
id = "rust-analyzer"
command = "rust-analyzer"
args = []
languages = ["rust"]
root_markers = ["Cargo.toml"]
workspace_markers = [{ file = "Cargo.toml", contains = "[workspace]" }]
install = "rustup component add rust-analyzer"
init_options = {}
settings = {}          # renvoyé à workspace/configuration (clé = section, ex. "rust-analyzer")
```

## 7. Installation des serveurs

**Révisé le 2026-12-03 (décision de l'auteur : IDE « clé en main »).** Les serveurs officiels sont **livrés avec
l'IDE** : l'installateur contient un Node figé, les serveurs npm (vtsls, vscode-langservers-extracted,
@tailwindcss/language-server) installés depuis un lockfile, et les binaires rust-analyzer, taplo et slint-lsp
téléchargés en version figée (empreinte SHA-256 vérifiée au build). Surcoût mesuré : ~55 Mo compressés. Ordre de
résolution d'une commande : `languages.toml` utilisateur → version mise à jour dans `<données>/servers` → version
livrée (ressources de l'app) → `PATH`. Un onglet « Modules » des Réglages liste chaque serveur (version, provenance :
livré / mis à jour / système / personnalisé, état) et permet de le **mettre à jour** au-delà de la version figée
(téléchargé dans `<données>/servers`, prioritaire sur la version livrée) ou de revenir à la version livrée, pour ne
jamais être bloqué. Ce qui ne peut pas être livré (chaîne Rust, composant `rust-src`, serveurs déclarés par
l'utilisateur) suit la règle ci-dessous.

Jamais silencieuse pour ce qui touche le système. Un serveur absent passe en « En échec » avec sa commande `install` ; l'interface affiche la
commande exacte et un bouton « Installer… » qui, **après confirmation**, l'exécute dans un **terminal visible** du
cœur, à la racine du projet (donc avec la chaîne Rust du projet pour rustup). Les serveurs npm s'installent dans un
dossier géré par l'IDE, `<données>/servers` (`npm install --prefix {servers} <paquet>`), pas en global : versions
maîtrisées, suppression facile, rien dans le `PATH` de l'utilisateur (*choix de l'assistant*). Le cœur les lance
avec `node <entrée du paquet>` plutôt que par le script `.cmd` de npm (Windows ne lance pas les `.cmd` sans `cmd /C`).

## 8. Choix des serveurs (*choix de l'assistant*)

- **TypeScript : vtsls** plutôt que typescript-language-server. Les deux pilotent `tsserver` (même mémoire), mais
  vtsls reprend l'extension TypeScript de VS Code : actions de code, imports automatiques, refactorisations,
  `typescript.tsdk` du projet (`node_modules/typescript`), complétion filtrée côté serveur (plus rapide sur gros
  projets). typescript-language-server reste déclarable dans `languages.toml`.
- ESLint, HTML, CSS, JSON : `vscode-langservers-extracted` ; Tailwind : `@tailwindcss/language-server` (racine :
  `package.json` qui contient `"tailwindcss"`) ; TOML : `taplo` (`@taplo/cli`) ; Slint : `slint-lsp`.
- **Prettier** : formatage par le `prettier` du projet (`--stdin-filepath`) quand une configuration Prettier existe,
  sinon par le serveur.

## 9. Débogage (DAP)

Placé en fin de Phase 2 (*choix de l'assistant*, le cahier ne le rattache à aucune phase). Crate `absinthe-dap`, même
architecture : le cœur est le seul client DAP, les sessions survivent aux fenêtres, les panneaux (Variables, Pile
d'appels, Console de débogage, barre de contrôle) ne font qu'afficher. Le cadrage `Content-Length` de DAP est celui
de LSP : `absinthe-dap` réutilise `absinthe_lsp::framing`. Adaptateurs : codelldb (Rust) et js-debug (Node/Next.js),
installés selon §7. Points d'arrêt persistés par projet et décalés avec les modifications du document.

## 10. Mémoire (Mac 8 Go)

Mesurée, pas promise : `docs/perf/phase2-*.md` publie la mémoire IDE + serveurs sur un projet Tauri réel (Rust +
React + Tailwind). Leviers : un serveur par racine, démarrage paresseux, arrêt à 10 min, réglages rust-analyzer
modérés par défaut (`cachePriming.enable = false` *à mesurer*). Objectif proposé *(choix de l'assistant, à valider)* :
IDE + rust-analyzer + vtsls + Tailwind < 2,5 Go sur le projet AbsintheIDE lui-même.
**Décision de l'auteur (2026-12-04)** : le budget porte sur « IDE + serveurs hors rust-analyzer » (< 2,5 Go, ~1 Go
mesuré) ; rust-analyzer est mesuré et suivi à part, sans fonction coupée.

## 11. Interface (règles de l'auteur)

Chaque action a une entrée visible (bouton, menu ou panneau) avec son raccourci dans l'infobulle et dans la liste de
« Réglages » ; raccourcis sûrs sur AZERTY (`KeyboardEvent.code` quand la touche demande AltGr ; ni `Ctrl+.` ni
`Ctrl+Alt+…`, qui est AltGr sous Windows). Proposés : complétion `Ctrl+Espace`, correction rapide `Alt+Entrée`
(comme JetBrains), définition `F12` et `Ctrl+clic`, références `Maj+F12`, renommer `F2`, formater `Maj+Alt+F`.
Fidélité à jet-01 (`docs/design/jet-01/screens/Main.png`) : soulignés ondulés, info-bulle d'erreur avec code
(`rustc E0412 · rust-analyzer`) et liste de corrections, onglets du bas *Problèmes (erreurs, avertissements)* /
*Cargo* / *Sortie*, barre d'état `✗ 1 ⚠ 2` et `✓ rust-analyzer`, compteurs d'erreurs dans l'explorateur.

## 12. Ce qui est vérifiable sur cette machine (Windows)

- rust-analyzer réel : le binaire de l'extension VS Code
  (`~/.vscode/extensions/rust-lang.rust-analyzer-*/server/rust-analyzer.exe`) ; le `rust-analyzer` du `PATH` est le
  proxy rustup **sans composant installé**. Test d'intégration ignoré par défaut, variable `ABSINTHE_TEST_RUST_ANALYZER`.
- Serveurs livrés (§7) : le script de build les télécharge en versions figées (empreintes vérifiées) dans un dossier
  ignoré par git ; rien n'est installé en global ni par `cargo install`.
- Non vérifiables ici : codelldb (adaptateur DAP, livraison décidée en Task 9), macOS et la mémoire sur le Mac 8 Go → point de passage de l'auteur.

## 13. Risques acceptés

- **Ouvrir un projet exécute du code du projet, sans décision de confiance** (revue finale de la phase 2, I3). Seul
  `.absinthe/launch.toml` est montré et autorisé avant de s'exécuter (§9) ; le reste part sans rien afficher :
  - vtsls lance le `node_modules/typescript/lib/tsserver.js` du projet dès l'ouverture d'un `.ts`
    (`autoUseWorkspaceTsdk`, tsdk du paquet le plus proche en monorepo) ;
  - « Formater » lance le Prettier du projet (§8) ;
  - ESLint et Tailwind chargent les configurations JS du projet (`eslint.config.js`, `tailwind.config.js`…) ;
  - rust-analyzer lance les `build.rs` et les macros procédurales du projet.

  Ouvrir un dépôt cloné non lu revient donc à exécuter son code, comme dans un IDE sans « mode restreint ». Accepté
  pour la phase 2 (décision de l'auteur : pas de modèle de confiance ici) ; une confiance par projet, comme celle de
  VS Code, est une question ouverte de `HANDOFF.md` (« à valider par l'auteur »).
