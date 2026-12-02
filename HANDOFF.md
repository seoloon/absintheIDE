# HANDOFF — AbsintheIDE (2026-12-02)

À lire en premier par la session suivante. Le reste du contexte est dans le dépôt :
`CAHIER_DES_CHARGES.md`, `docs/superpowers/specs/2026-12-02-phase0-1-fondations-design.md`,
`docs/superpowers/plans/` (feuille de route + plans par phase, règle de révision dans `README.md`),
`docs/adr/` (décisions), `docs/perf/` (mesures et procédure Mac), `docs/design/jet-01/` (référence visuelle).

## Où on en est

- **Phase 0** (prototype `spikes/phase0/`) : faite sous Windows, fusionnée. Restent côté auteur : les 5 scénarios
  de glisser-déposer à la souris et les mesures sur le Mac 8 Go (`docs/perf/PROCEDURE-macos.md`), puis le go / no-go.
- **Phase 1** (`docs/superpowers/plans/2026-12-02-phase1-fondations.md`) : tâches 1 à 10 faites, plus :
  - design **jet-01** appliqué (marque, jetons, workbench, accueil) et passe de fidélité côte à côte avec les maquettes ;
  - **réglages** (thème, densité) enregistrés par le cœur dans `settings.json`, panneau « Réglages » (`Ctrl+,`) ;
  - **aperçu Markdown** en direct (bouton œil du groupe d'éditeurs, `Ctrl+Maj+V`) ;
  - document **propre si l'on revient au texte enregistré** (comparaison de contenu, comme RustRover) ;
  - le **logo** de la barre de titre ouvre la fenêtre d'accueil ; « Fermer le projet » dans le menu du projet ;
  - fond noir entre les panneaux ; panneaux latéraux et du bas de taille fixe au redimensionnement.

## Reste à faire (dans cet ordre)

1. **Taille minimale de fenêtre + interface parfaitement responsive** (demande de l'auteur, pas encore commencée) :
   `minWidth/minHeight` sur toutes les fenêtres (config + `WebviewWindowBuilder::min_inner_size`), largeur mini de
   l'explorateur et des groupes dockview (contraintes), accueil qui passe en une colonne sous ~900 px, barre de titre
   et barre d'état qui tronquent/masquent proprement. Vérifier par captures à plusieurs tailles (voir « Méthode »).
2. **Task 11** du plan Phase 1 : mesures release (`scripts/perf/measure-windows.ps1`, déjà adapté ; `ABSINTHE_PERF=1`),
   `docs/perf/phase1-windows.md`, gabarit macOS, `docs/checklists/phase1.md`, mise à jour de la procédure Mac.
   Adapter aussi `measure-macos.sh` du spike à l'app (binaire `absinthe`, dossier `dev.coresys.absinthe`).
3. **Revue finale** de toute la branche Phase 1 (skill `superpowers:requesting-code-review`, modèle le plus capable),
   puis corrections, puis point de passage Mac de l'auteur.
4. Le reste de la feuille de route (phases 2 à 6) : relire chaque plan avant de démarrer (règle de révision).

Le registre détaillé de la Phase 1 (décisions « Ruling », vérifications) est dans
`.superpowers/sdd/2026-12-02-phase1-fondations/progress.md` (non versionné, gardé sur la machine).

## Méthode qui marche (à réutiliser)

- **Piloter l'app sans souris** (l'auteur travaille sur la même machine) : lancer avec
  `WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS="--remote-debugging-port=9222" pnpm tauri dev`, puis
  `node scripts/test/cdp.mjs <label-fenêtre> eval|click|rclick|type|enter|key|shot|shotat|evalat …`
  (`shotat <png> 1440 900` = capture à la taille des maquettes, `evalat w h <js>` = évaluer sous une autre taille).
  Comparaison : `python scripts/test/compare-mockup.py <maquette.png> <capture.png> <sortie.png> x y w h`.
  Passer le JS par fichier (`eval @fichier.js`) : le lanceur Volta de `node` interprète `>` et `|` dans les arguments.
- **Fidélité au design** : capturer à 1440×900 (×2), empiler la même zone de la maquette `docs/design/jet-01/screens/*.png`
  et de l'app, lister chaque écart, corriger. L'auteur est exigeant sur ce point (voir mémoire `design-fidelity`).
- Jamais de capture d'écran complète du bureau (`CopyFromScreen`) : elle capture les autres applications de l'auteur.

## Pièges connus

- **Signature GPG** : le cache de la phrase secrète expire ; un commit peut échouer par délai dépassé. Demander à
  l'auteur de « retry » (il saisit la phrase dans pinentry). Ne jamais contourner la signature.
- **Barres obliques inverses** : l'outil shell les réécrit dans les heredocs et le Python en ligne ; écrire les
  fichiers qui en contiennent avec l'outil d'écriture de fichiers. Python sur cette machine : toujours `encoding="utf-8"`.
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
cargo test --workspace           # 82 tests Rust
cargo clippy --workspace -- -D warnings
pnpm -C ui typecheck && pnpm -C ui test   # 15 tests TS (node --test)
```
