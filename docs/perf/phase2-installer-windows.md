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
  propre `node_modules`), vtsls de `typescript@5.9.3` (23 Mo). Le premier ne sert qu'au serveur ESLint de ce paquet.
- **Node 26** pèse 41 Mo compressé en zip (`node.exe` 96 Mo), plus que les ~28 Mo de l'estimation.
- taplo (natif, 5 Mo) et slint-lsp (18 Mo) n'étaient pas dans l'estimation.

Pistes (non appliquées, décision de l'auteur) : forcer une seule version de TypeScript (`overrides` npm, à vérifier
avec le serveur ESLint), retirer de Node ce qui ne sert pas à l'IDE (`CHANGELOG.md`, `corepack`, `include/` sur
macOS).

## Réserves

- Mesuré sous Windows uniquement. macOS : les archives sont plus lourdes (Node 58–60 Mo en `.tar.gz`, slint-lsp
  universel 34,7 Mo) ; à mesurer sur le Mac avec la procédure `PROCEDURE-macos.md`. Les binaires livrés dans le
  `.app` devront être signés avec l'application pour la notarisation (non traité ici).
- Le premier `pnpm tauri dev` après la Task 5b télécharge ~82 Mo et lance `npm ci` (24 s ici) ; ensuite le script
  rend la main en 0,1 s.
