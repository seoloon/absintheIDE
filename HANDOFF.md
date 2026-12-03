# HANDOFF — AbsintheIDE (2026-12-03)

À lire en premier par la session suivante. Le reste du contexte est dans le dépôt :
`CAHIER_DES_CHARGES.md`, `docs/superpowers/specs/` (conceptions), `docs/superpowers/plans/` (feuille de route + plans
par phase, règle de révision dans `README.md`), `docs/adr/` (décisions, dont 0007 pour le LSP), `docs/perf/` (mesures
et procédure Mac), `docs/design/jet-01/` (référence visuelle), `docs/checklists/` (vérifications de fin de phase).

## Où on en est

- **Phase 0** : faite sous Windows. Restent côté auteur : glisser-déposer à la souris et mesures sur le Mac 8 Go.
- **Phase 1** : faite sous Windows (taille minimale et interface responsive, mesures `docs/perf/phase1-windows.md`,
  revue finale et corrections). Restent côté auteur : `docs/checklists/phase1.md` (souris, macOS).
- **Phase 2 — Intelligence** (`docs/superpowers/plans/2026-12-02-phase2-intelligence.md`, conception
  `docs/superpowers/specs/2026-12-02-phase2-intelligence-design.md`, ADR 0007) :
  - **2a fait** — Task 1 multiplexeur LSP (`9ad22be`), Task 2 registre `languages.toml`, racines, superviseur (`8ed3736`).
  - **2b en cours** :
    - Task 3 faite (`4a0eed7`, `de0dc74`) : diagnostics (soulignés + carte d'erreur), complétion, survol, signature,
      F12, Maj+F12 par notre propre commande (références aussi dans les fichiers fermés), Maj+Alt+F ; HTML des
      serveurs assaini par DOMPurify ; un seul processus par serveur partagé entre fenêtres.
    - Task 4 faite (`ed526a9`, `87203a4`) : renommage (F2, aperçu, fichiers fermés modifiés puis enregistrés),
      actions de code (Alt+Entrée, ampoule, carte de survol), `workspace/applyEdit`, indices en ligne (réglage).
      Les modifications des documents ouverts dans la fenêtre qui renomme sont annulables par Ctrl+Z ; un document
      modifié n'est jamais fermé sans être enregistré ; erreurs LSP dans un bandeau cscl-ui en français.
  - **Prochaine étape : Task 5** — panneaux Problèmes et Sortie, état des serveurs dans la barre d'état, compteurs
    dans l'explorateur, installation confirmée d'un serveur absent. Puis 2c (Tasks 6–8 : Cargo, TypeScript/Next,
    Slint) et 2d (Tasks 9–11 : débogage DAP, mesures).
- **Phase 3** : plan provisoire ; ajout le 2026-12-02 de l'**autocomplétion dans le terminal** (Task 7, demande de
  l'auteur, `fd81a88`) et de Docker comme source en Phase 5.

Registre détaillé de la phase 2 (décisions « Ruling », remarques mineures reportées, état des tâches) :
`.superpowers/sdd/2026-12-02-phase2-intelligence/progress.md` (non versionné, gardé sur la machine). Reprendre avec
le skill `superpowers:subagent-driven-development` : le registre dit où reprendre (Task 5). Les remarques mineures
reportées des Tasks 3 et 4 y sont listées pour la revue finale de la phase 2 (dont deux corrections d'une ligne :
fermeture de document et vérification « garder ouvert » sous le même verrou ; boucle arrêtée si `pull_updates` échoue).

## À valider par l'auteur

- La conception de la phase 2 et les décisions *(choix de l'assistant)* du plan (vtsls, serveurs npm dans
  `<données>/servers`, pas de `languages.toml` par projet, limites de relance, arrêt à 10 min d'inactivité).
- **Test automatique de l'assainissement HTML** : il faut `jsdom` en dépendance de dev (refusé par les permissions
  pendant la session) ; aujourd'hui vérifié à la main dans la webview.
- Erreur dans `languages.toml` : boîte de dialogue native au démarrage en attendant le panneau Sortie (Task 5).
- Raccourcis des menus affichés en touches (`Kbd`) grâce à un **patch local de cscl-ui** (`patches/`, `pnpm-workspace.yaml`) : champ `shortcut?: string` sur `item`/`checkbox-item` de `MenuEntry`. À reprendre dans cscl-ui (dépôt de l'auteur), puis retirer le patch et `patchedDependencies`.
- Titres des actions de code en anglais (texte du serveur), plus nombreux que sur la maquette.
- Modifications envoyées par le serveur après une commande (`workspace/applyEdit`) : appliquées par le cœur, donc
  pas annulables par Ctrl+Z.
- Observé sur une capture de l'instance de vérification : **deux onglets « Explorateur »** côte à côte (disposition
  restaurée ou bug ?) et **3 240 Mo** dans la barre d'état (rust-analyzer compris ?) — à vérifier (mesures en Task 11).
- Plan phase 3, autocomplétion du terminal : ne jamais exécuter les « générateurs » des spécifications Fig.

## Méthode qui marche (à réutiliser)

- **Piloter l'app sans souris** (l'auteur travaille sur la même machine) : lancer une **seconde instance isolée** avec
  `WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS="--remote-debugging-port=9222" pnpm tauri dev`, puis
  `node scripts/test/cdp.mjs <label-fenêtre> eval|click|rclick|type|enter|key|shot|shotat|evalat …`
  (`shotat <png> 1440 900` = capture à la taille des maquettes, `evalat w h <js>` = évaluer sous une autre taille).
  Comparaison : `python scripts/test/compare-mockup.py <maquette.png> <capture.png> <sortie.png> x y w h`.
  Passer le JS par fichier (`eval @fichier.js`) : le lanceur Volta de `node` interprète `>` et `|` dans les arguments.
  Ne pas toucher à un `app:dev` que l'auteur fait tourner.
- **Vrai rust-analyzer** : celui du `PATH` est le proxy rustup sans composant (échoue → état « En échec », normal).
  Préfixer le `PATH` par `~/.vscode/extensions/rust-lang.rust-analyzer-*/server/` pour les vérifications ; test
  réel : `ABSINTHE_TEST_RUST_ANALYZER=<binaire> cargo test -p absinthe-lsp --test rust_analyzer -- --ignored`.
- Scénarios de renommage / correction sur le dépôt lui-même : toujours remettre le dépôt propre (renommer en
  retour ou `git checkout` des fichiers touchés), jamais de commit du symbole renommé.
- **Fidélité au design** : capturer à 1440×900 (×2), empiler la même zone de la maquette `docs/design/jet-01/screens/*.png`
  et de l'app, lister chaque écart, corriger. L'auteur est exigeant (mémoire `design-fidelity`) : aucun élément de
  bibliothèque non stylé (ex. boîtes de dialogue CodeMirror brutes) ne doit rester visible.
- Jamais de capture d'écran complète du bureau (`CopyFromScreen`) : elle capture les autres applications de l'auteur.

## Pièges connus

- **Signature GPG** : le cache de la phrase secrète expire ; un commit d'un sous-agent échoue par délai dépassé.
  Les changements restent indexés et la commande est notée dans `.superpowers/pending-commits.md` ; relancer le
  commit depuis la session principale (l'auteur saisit la phrase dans pinentry). Ne jamais contourner la signature.
- **@codemirror/lsp-client 6.3.1** : renommage sans `documentChanges` ni fichiers fermés, pas d'actions de code,
  références limitées aux fichiers ouverts, erreurs par `showDialog` non stylé, HTML non assaini par défaut → tout cela
  est remplacé chez nous (`ui/src/lsp/`). `LSPPlugin.prototype.reportError` est remplacé globalement (`shortcut:`).
- **@codemirror/collab** : une mise à jour reçue est « distante » et hors historique d'annulation ; une modification
  qui doit être annulable s'applique en transaction locale dans la fenêtre (voir `ui/src/lsp/applyEdit.ts`).
- `Lsp::open` fait un `tokio::spawn` : l'appeler depuis une commande `async` ou une tâche tokio. Ordre des verrous
  `app` → `doc_servers` (documenté dans `src-tauri/src/state.rs`) ; jamais de verrou `Core` pendant un `await`.
- **Barres obliques inverses** : l'outil shell les réécrit dans les heredocs et le Python en ligne ; écrire les
  fichiers qui en contiennent avec l'outil d'écriture de fichiers. Python sur cette machine : toujours `encoding="utf-8"`
  et `newline=""` (sinon fins de ligne réécrites).
- **cscl-ui** : `rounded-lg` = 14 px, `rounded-md` = 8 px (jetons cscl, pas Tailwind). Correspondance maquette :
  lignes 6 px, contrôles 8 px, panneaux 14 px. `SegmentedControl` de cscl dessine des puces accent : le composant
  local `ui/src/lib/Segmented.tsx` suit la maquette (candidat à une variante cscl-ui).
- **dockview** : paquet React = `dockview-react` ; priorité de mise en page posée via le champ interne `_priority`
  (pas d'API publique) + `proportionalLayout={false}` — à revérifier à chaque mise à jour de dockview.
- **ConPTY** (Windows) envoie `ESC[6n` au démarrage d'un terminal et attend la réponse (xterm.js répond).
- Commandes Tauri qui touchent disque, processus ou fenêtres : toujours `async` (sinon thread principal / blocage).

## Commandes

```
pnpm install                     # racine (workspace pnpm : ui/)
pnpm tauri dev                   # app en développement (CLI Tauri depuis la racine)
pnpm tauri build --no-bundle     # release : target/release/absinthe.exe
cargo test --workspace           # ~140 tests Rust (1 ignoré : rust-analyzer réel)
cargo clippy --workspace --all-targets -- -D warnings
pnpm -C ui typecheck && pnpm -C ui test   # 24 tests TS (node --test)
```
