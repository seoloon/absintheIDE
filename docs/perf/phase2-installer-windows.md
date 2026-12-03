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

## Réserves

- Mesuré sous Windows uniquement. macOS : les archives sont plus lourdes (Node 58–60 Mo en `.tar.gz`, slint-lsp
  universel 34,7 Mo) ; à mesurer sur le Mac avec la procédure `PROCEDURE-macos.md`. Les binaires livrés dans le
  `.app` devront être signés avec l'application pour la notarisation (non traité ici).
- Le premier `pnpm tauri dev` après la Task 5b télécharge ~82 Mo et lance `npm ci` (24 s ici) ; ensuite le script
  rend la main en 0,1 s.
