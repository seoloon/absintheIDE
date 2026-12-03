# Phase 2 — taille de l'installateur Windows avec les serveurs livrés (Task 5b)

Date : 2026-12-03 · Build : release (`pnpm tauri build --no-bundle`, puis `pnpm tauri bundle --bundles nsis`),
binaire `absinthe.exe` 7,7 Mo · branche `main` après la Task 5b (serveurs livrés, onglet « Modules »).

**Machine :** AMD Ryzen 7 7700X, Windows 11 Pro build 26300.

## Méthode

Un seul binaire release, deux installateurs NSIS :
- **sans les serveurs** : `pnpm tauri bundle --bundles nsis --config '{ "bundle": { "resources": null } }'` (même
  binaire, aucune ressource) ;
- **avec les serveurs** : `pnpm tauri bundle --bundles nsis` (configuration du dépôt : `src-tauri/resources/servers/`
  rempli par `scripts/fetch-servers.mjs`, plus `THIRD_PARTY_LICENSES.md`).

## Résultats

| Installateur NSIS | Taille |
|---|---|
| Sans les serveurs | **2,98 Mo** (2 977 920 octets) |
| Avec les serveurs (Windows x64) | **71,36 Mo** (71 359 816 octets) |
| **Surcoût** | **+68,4 Mo** (objectif de la conception : ≈ +55 Mo) |

Création de l'installateur avec les serveurs : 2 min 09 s (7 662 fichiers ; 9 s sans).

Contenu installé (`servers/windows-x64/`, 310 Mo décompressés) :

| Module | Version | Décompressé | Téléchargé (archive officielle) |
|---|---|---|---|
| Node (lance les serveurs npm, met à jour les modules) | 26.14.0 | 108 Mo (dont `node.exe` 96 Mo, npm 13 Mo) | 41,1 Mo |
| Serveurs npm (`servers/package-lock.json`, 47 paquets) | vtsls 0.3.0, vscode-langservers-extracted 4.10.0, @tailwindcss/language-server 0.16.0 | 114 Mo | — |
| rust-analyzer | 2026-11-30 | 39 Mo (sans le `.pdb` de 15 Mo de l'archive) | 18,2 Mo |
| slint-lsp | 1.19.1 | 38 Mo | 17,7 Mo |
| taplo | 0.10.0 | 14 Mo | 5,2 Mo |

## Pourquoi plus que +55 Mo

- **TypeScript deux fois** : vscode-langservers-extracted dépend de `typescript@^4` (64 Mo décompressés, dans son
  propre `node_modules`), vtsls de `typescript@5.9.3` (23 Mo). Le premier ne sert qu'au JavaScript des `<script>`
  du serveur HTML de ce paquet (le serveur ESLint utilise l'ESLint du projet). → **corrigé en Task 7**, ci-dessous.
- **Node 26** pèse 41 Mo compressé en zip (`node.exe` 96 Mo), plus que les ~28 Mo de l'estimation.
- taplo (natif, 5 Mo) et slint-lsp (18 Mo) n'étaient pas dans l'estimation.

Piste restante : retirer de Node ce qui ne sert pas à l'IDE (`CHANGELOG.md`, `corepack`, `include/` sur macOS).

## Task 7 (2026-12-03) : un seul TypeScript

`servers/package.json` force `typescript@5.9.3` (celui de vtsls) pour vscode-langservers-extracted (`overrides`) :
npm n'installe plus le `typescript@4.9.5` imbriqué. Vérifié dans l'app : le serveur HTML répond dans un `<script>`
(complétion, survol, erreurs de syntaxe) comme avant ; CSS, JSON et ESLint inchangés.

Même méthode, même binaire release (8,1 Mo, après la Task 7), seul le dossier `npm/` change :

| Installateur NSIS | Taille |
|---|---|
| Sans les serveurs | 3,10 Mo (3 096 635 octets) |
| Avec les serveurs, deux TypeScript (avant) | 71,48 Mo (71 483 437 octets) |
| Avec les serveurs, un TypeScript (après) | **64,20 Mo** (64 196 981 octets) |
| **Gain** | **−7,29 Mo** (surcoût des serveurs : +68,4 → **+61,1 Mo**) |

Serveurs npm décompressés : 118,7 Mo → 51,9 Mo (5 712 → 5 598 fichiers).

Constaté au passage (avant comme après, non corrigé : code du paquet) : le serveur HTML cherche les `lib.*.d.ts` de
TypeScript dans `npm/node_modules/node_modules/typescript/lib` (chemin calculé depuis `lib/`, journal « Unable to load
library ») : dans un `<script>`, la complétion ne connaît pas les types du DOM (`document.`) et ne propose que les mots
du script.

## Task 9 (2026-12-03) : adaptateurs de débogage

Politique « clé en main » : un adaptateur est livré dans l'installateur s'il ajoute au plus **25 Mo** à l'installateur
NSIS ; sinon il devient un module figé (version + SHA-256 du manifeste) installé en un clic depuis « Réglages ›
Modules › Installer », jamais en global.

**Méthode (estimation, pas de build NSIS)** : le contenu installé de chaque adaptateur est mis dans une archive tar,
compressée en LZMA (`lzma.compress(preset=9)` de Python ; LZMA est la compression par défaut du NSIS de Tauri). C'est
une estimation : codelldb dépasse le seuil d'un tiers (33 contre 25 Mo), assez pour décider sans build complet. À
confirmer par la méthode ci-dessus (deux installateurs) lors des mesures de la Task 11.

| Adaptateur | Version | Fichier publié (win-x64) | Installé | LZMA (≈ surcoût NSIS) | Décision |
|---|---|---|---|---|---|
| js-debug (`js-debug-dap`, lancé par le Node livré) | 1.140.1 | 1,25 Mo (`.tar.gz`) | 2,6 Mo | **≈ +1,1 Mo** | **livré** (dossier `js-debug/`) |
| codelldb (adaptateur + LLDB 130 Mo) | 1.12.3 | 50,9 Mo (`.vsix`) | 138 Mo | **≈ +33,2 Mo** | **non livré** : « Installer » (Modules) |

- macOS : codelldb pèse 45,4 Mo (`darwin-arm64.vsix`) et 47,7 Mo (`darwin-x64.vsix`) compressés en zip : même
  décision ; js-debug est le même fichier sur toutes les plateformes. À mesurer sur le Mac (`PROCEDURE-macos.md`).
- codelldb n'est jamais pris dans le `PATH` : tant qu'il n'est pas installé, une configuration `lldb` échoue avec
  « Réglages › Modules › codelldb › Installer ». Vérifié ici : `fetch-servers.mjs install <dossier> codelldb`
  télécharge la version figée, vérifie la SHA-256 publiée par GitHub et installe `adapter/codelldb.exe` et `lldb/`
  (138 Mo) ; de même pour js-debug (2,6 Mo).
- Le prochain `pnpm tauri dev` télécharge js-debug (1,25 Mo) dans `src-tauri/resources/servers/` (le manifeste a
  changé : le script refait son tour, sans retélécharger ce qui est déjà là).

## Réserves

- Mesuré sous Windows uniquement. macOS : les archives sont plus lourdes (Node 58–60 Mo en `.tar.gz`, slint-lsp
  universel 34,7 Mo) ; à mesurer sur le Mac avec la procédure `PROCEDURE-macos.md`. Les binaires livrés dans le
  `.app` devront être signés avec l'application pour la notarisation (non traité ici).
- Le premier `pnpm tauri dev` après la Task 5b télécharge ~82 Mo et lance `npm ci` (24 s ici) ; ensuite le script
  rend la main en 0,1 s.
