# Phase 3 — mesures Windows

Date : 2026-12-05 · Build : release (`pnpm tauri build --no-bundle`, identifiant de l'instance de vérification
`dev.coresys.absinthe.verify`), binaire `absinthe.exe` **14,0 Mio** (phase 2 recompilée au même moment : 8,4 Mio ;
+5,6 Mio, dont les 21 spécifications de complétion du terminal embarquées) · branche `main` à `dc45788` (Tasks 1–12,
8b et 14) · serveurs livrés inchangés depuis la phase 2.

**Machine :** AMD Ryzen 7 7700X (8 cœurs), 31 Go, Windows 11 Pro build 26300, WebView2 158, Git 2.45.1. La fenêtre
mesurée était sur l'écran **60 Hz** (intervalle `requestAnimationFrame` médian 16,7 ms), pas sur l'écran 120 Hz de la
phase 1.

**Charge :** l'auteur avait ses applications ouvertes (RustRover, une autre application WebView2, Spotify), sans
compilation ni travail lourd pendant les mesures ; processeur à 17–40 % selon `Win32_Processor.LoadPercentage` au
début (échantillonnage WMI compris), chaque autre processus sous 3 %. Les compilations de cette tâche étaient finies
avant chaque mesure.

**Dépôts :** ce dépôt (« AbsintheIDE », 583 fichiers suivis), et le dépôt synthétique de 100 000 fichiers
(`node scripts/test/gen-big-repo.mjs <dossier>` : 100 000 fichiers texte, 2 000 commits linéaires, 430 Mo, HEAD
`b263b8fe`, déterministe ; 21 fichiers modifiés et 5 non suivis dans la copie de travail, dont
`big/ten_thousand.rs` modifié une ligne sur 50). Méthode commune : instance isolée pilotée par CDP
(`--remote-debugging-port=9222`), jamais l'app de l'auteur.

## Résumé (budgets de la conception §10)

| Mesure | Résultat | Budget | OK |
|---|---|---|---|
| Palette : `Ctrl+K` → affichée (`palette-open`) | AbsintheIDE p50 **10,2** / p95 **16,0** ms ; 100 000 fichiers p50 10,8 / p95 **17,5** ms (n = 29 chacun) | < 50 ms | ✅ |
| Palette : frappe → fichiers filtrés, IPC comprise (`palette-filter`) | 100 000 fichiers p50 **41,9** / p95 **61,9** ms (n = 44) ; AbsintheIDE p50 30,2 / p95 **38,7** ms (n = 39) | < 30 ms p95 | ❌ |
| Recherche : premiers résultats, AbsintheIDE | **14–47 ms** en médiane selon le motif, max 51 ms (IPC comprise) | < 300 ms | ✅ |
| Recherche : annulation | **0,55 ms** médiane, 0,92 ms max (banc, 100 000 fichiers, annulée 150 ms après le départ) | < 100 ms | ✅ |
| Recherche littérale complète, 100 000 fichiers | **1,32–1,37 s** dans l'app (motif présent dans 10 ou 1 000 fichiers) | < 3 s | ✅ |
| … interface à 60 i/s pendant la recherche | ≤ 159 résultats : aucune image > 16,8 ms ; 1 000 résultats : une image de 383 ms ; **10 000 résultats : images de 0,4 à 2,1 s pendant ~12 s** ; **après la liste virtualisée (vague finale) : 10 000 résultats, image max 16,9 ms** (4 passages) | 60 i/s | ✅ (remesuré) |
| `git status` AbsintheIDE / 100 000 fichiers | p50 **65** / p95 69 ms ; p50 **121** / p95 128 ms (n = 20) | < 150 ms / < 1,5 s | ✅ |
| Historique : défilement sans saut d'image (5 000 commits) | **non refait** ; Task 5 : image max **17,1 ms** | 60 i/s | ✅ (Task 5) |
| Historique : première page (500 commits) affichée | panneau peint en **84–99 ms** (n = 6, 100 000 fichiers) ; `git_log` seul p50 57,8 / p95 60,8 ms | < 300 ms | ✅ |
| Diff d'un fichier de 10 000 lignes | **107–126 ms** (n = 6) — **et le diff affiché est faux** : un seul bloc de 9 951 lignes au lieu de 200 ; **après le diff par lignes (vague finale) : 200 blocs, justes, en 132–157 ms** (médiane 143, n = 7), dont ~10 ms de diff | < 100 ms | ❌ (diff juste ; budget toujours manqué) |
| Terminal : espace → menu de suggestions | PowerShell p95 **36,2** / 35,2 ms ; Git Bash p95 **35,5** / 35,7 ms (n = 30 par ligne) | < 50 ms p95 | ✅ |
| Mémoire au repos ajoutée par la phase (100 000 chemins indexés) | **+22 Mo** (cœur +18 Mo, interface +4 Mo, dans le bruit) | < 30 Mo | ✅ |
| IDE + serveurs hors rust-analyzer, ce dépôt (scénario de la phase 2) | **973 Mo** (phase 2 : ~965 Mo) | < 1,2 Go (décision de l'auteur) | ✅ |
| dont rust-analyzer (suivi à part) | **3 107 Mo** (phase 2 : 2 893–2 924 Mo) | — | — |
| ADR 0006 : terminal 50 Mo, gel max | médiane **117 ms**, max **233 ms** sur 10 passages ; 17 ms au premier passage d'un terminal neuf (2 fois sur 2) ; machine **non au repos** (17–58 %) | < 100 ms | ❌ (provisoire) |
| `git status` : un seul en vol | par construction (`Repo::status`, file par copie de travail) ; non mesuré | — | — |

## Palette

**Méthode** : `scripts/perf/phase3-probes.mjs palette 30` puis `filter …` ; `Ctrl+K` par événement clavier CDP, 30 fois, mesure
`palette-open` de l'app (marque au `keydown` → double `requestAnimationFrame` après le montage) ; puis, palette
ouverte sur « Tout », cinq requêtes tapées une touche toutes les 250 ms (`tenthous`, `lambdaorbit`, `quartz42`,
`coreriver`, `mdnimbus` ; sur AbsintheIDE `workspace`, `statusbar`, `palette`, `gitstore`, `keymap`), mesure
`palette-filter` (horodatage de l'événement `input` → fichiers du cœur peints, double rAF). Le premier `palette-open`
(montage à froid) est écarté.

Décomposition du filtrage :

| | 100 000 fichiers | AbsintheIDE |
|---|---|---|
| `palette_files` seul (IPC comprise, mêmes préfixes, limite 5 ou 50) | p50 10,7 / p95 **28,2** / max 38,6 ms | p50 0,8 / p95 **1,2** ms |
| plancher de la sonde : double rAF depuis un instant quelconque, écran 60 Hz | p50 22,4 / p95 28,9 ms | idem |
| bout à bout (`palette-filter`) | p50 41,9 / p95 61,9 ms | p50 30,2 / p95 38,7 ms |

- **Budget non tenu.** Même raisonnement qu'en phase 1 pour la frappe : la sonde va jusqu'à la présentation de
  l'image (double rAF) ; sur un écran 60 Hz, ce plancher est déjà de ~29 ms au p95. Sur AbsintheIDE, le travail
  propre (cœur + rendu React) est d'environ 10 ms ; sur 100 000 chemins, le tri de nucleo pèse jusqu'à 28 ms pour les
  requêtes d'une ou deux lettres (presque tout correspond), puis ~10 ms.
- **À décider par l'auteur** (ADR 0006) : reformuler ce budget comme celui de la frappe (« p95 ≤ plancher d'affichage
  + n ms », ou mesuré au simple rAF), et/ou accélérer les requêtes très courtes sur un gros index (ne trier que les
  N meilleurs, ou attendre une deuxième lettre au-delà de 50 000 chemins).

## Recherche

**Méthode, dans l'app** : `search_start` appelé depuis la page (même requête que le panneau : littérale, sans casse,
plafond 10 000 occurrences), chronomètre jusqu'au premier événement `searchResults` non vide et jusqu'à `done` ;
7 recherches par motif sur AbsintheIDE, 5 sur le dépôt synthétique. **Banc** (`absinthe-search` seul, release, cache
disque chaud) : premier fichier trouvé et durée totale, crate actuel contre une copie sans la deuxième lecture ;
annulation par un autre fil 150 ms après le départ d'une recherche sans plafond, durée jusqu'au retour de `search`.

| Motif (AbsintheIDE, dans l'app) | Fichiers | Premiers résultats p50 / max | Fin p50 |
|---|---|---|---|
| `useState` | 45 | 14,4 / 16,6 ms | 14,5 ms |
| `BINDINGS` | 29 | 15,9 / 31,9 ms | 15,9 ms |
| `fn ` | 136 | 23,9 / 24,5 ms | 24,1 ms |
| `the` (plafond de 10 000 atteint) | 374 | 47,3 / 51,3 ms | 47,8 ms |

| Motif (100 000 fichiers) | Fichiers | Premiers résultats p50 (app) | Fin p50 (app) |
|---|---|---|---|
| `needle_unique` | 10 | 266 ms | 1 341 ms |
| `marker_rare` | 1 000 | 707 ms | 1 333 ms |
| `const ID_1` (plafond atteint) | 10 000 | 17 ms | 1 337 ms |

Les premiers résultats de `marker_rare` arrivent tard parce que le générateur range tous ses fichiers dans le même
dossier (`crates/theta/…`) : c'est l'ordre du parcours, pas le moteur.

**La deuxième lecture (Task 7)** : un fichier qui correspond est relu pour y chercher des fins de ligne rares (FF, CR
seul…). Banc, 7 passages, médianes :

| Motif (100 000 fichiers) | Fichiers relus | Avec | Sans | Écart |
|---|---|---|---|---|
| `needle_unique`, `marker_rare` | 10 / 1 000 | 1 315 / 1 348 ms | 1 319 / 1 322 ms | dans le bruit |
| `const ID_1` (plafond) | 10 000 | 1 325 ms | 1 204 ms | **+121 ms (+10 %)** |
| `_core/` (plafond, fichiers courts trouvés vite) | 10 000 | 382 ms | 262 ms | **+120 ms (+46 %)** |
| `fn ` sans plafond (hors interface) | 100 000 | 2 710 ms | 1 504 ms | +1,2 s |

- Premiers résultats : inchangés (3–4 ms dans tous les cas).
- Avec le plafond de 10 000 occurrences, la relecture coûte au pire ~12 µs par fichier, ~120 ms : sensible mais sous
  le budget de 3 s. Le `shortcut:` de `crates/search/src/lib.rs` peut rester ; à replier dans la première lecture si
  le plafond est un jour relevé.

**Fluidité de l'interface** (`Ctrl+Maj+F`, motif tapé dans le panneau, boucle `requestAnimationFrame`, plus grand
écart entre deux images) :

| Résultats affichés | Dépôt | Plus grande image | Images > 50 ms |
|---|---|---|---|
| 10 | 100 000 fichiers | 50 ms | 0 |
| 159 | AbsintheIDE | 16,8 ms | 0 |
| 1 000 | 100 000 fichiers | 383 ms | 4 |
| 10 000 (`the`, 2 lots) | AbsintheIDE | 567 ms | 3 |
| 10 000 (`const ID_1`, 28 lots) | 100 000 fichiers | **2 100 ms** | 21, sur ~12 s |

- **Budget « 60 i/s » non tenu dès ~1 000 résultats.** La liste n'est pas virtualisée (`shortcut:` de la Task 7) :
  chaque lot (toutes les 50 ms) refait le rendu de toute la liste, qui atteint 130 000 nœuds DOM à 10 000 résultats ;
  l'interface reste figée ~11 s après la fin de la recherche du cœur (1,34 s). Vider une telle liste (nouvelle
  recherche) fige encore 0,5–0,75 s. Ouvrir l'Historique pendant ce temps a pris 2,7 s au lieu de 0,1 s.
- Correction à prévoir : liste virtualisée (comme l'Historique) et rendu par lot sans tout reconstruire.

## Vague de corrections de fin de phase (2026-12-05)

Instance isolée `tauri dev --release` (cœur optimisé, interface servie par `vite preview` d'un build de production),
dépôt synthétique de 20 000 fichiers (`gen-big-repo.mjs <dossier> 20000 50`, même `big/ten_thousand.rs`), écran 60 Hz,
machine non au repos (applications de l'auteur ouvertes).

- **Diff de `big/ten_thousand.rs`** (index ↔ copie de travail, une ligne sur 50 changée) : de l'appel `open_diff` à
  la vue peinte avec ses blocs (double rAF), une mesure par chargement de fenêtre : 157, 153, 144, 148, 132, 142,
  137 ms. **200 blocs** (« Bloc 1 sur 200 », +200 −200), chacun indexable seul. Le diff lui-même (lignes, puis
  caractères dans chaque bloc) prend 9,7 ms en médiane (max 17 ms) sous Node pour 10 000 lignes et 200 blocs, contre
  66 ms pour le diff précis par caractères : le reste est la lecture des deux côtés et la construction des deux vues.
  **Budget de 100 ms toujours manqué** (+43 ms en médiane), mais le diff affiché est juste.
- **Recherche de `fn `** (10 000 résultats, plafond atteint) : `Ctrl+Maj+F`, motif tapé, images mesurées 8 s : image
  max **16,9 ms**, aucune > 50 ms, sur 4 passages (avant : images de 0,4–2,1 s pendant ~12 s). Flèches haut / bas,
  repli d'un fichier et menus contextuels vérifiés sur la liste virtualisée (37 lignes dans le DOM).

## Git

- **`git status`** : la commande exacte du cœur (`git -c core.quotepath=false -c color.ui=false -c core.fsmonitor=false
  status --porcelain=v2 -z --branch --show-stash --untracked-files=all --ignore-submodules=dirty --ignored=matching`),
  lancée 20 fois après 3 passages de chauffe, horloge de Git Bash (lancement du processus compris). AbsintheIDE :
  min 62, p50 65, p95 69, max 70 ms. 100 000 fichiers : min 114, p50 121, p95 128, max 128 ms. L'analyse de la sortie
  (`spawn_blocking`) n'est pas comptée : 26 entrées ici.
- **Historique** : `git_log` (500 commits, page 1) appelé 10 fois depuis la page ; puis `Ctrl+Maj+H` 6 fois, du
  `keydown` à la première image où la liste a plus de 5 lignes (double rAF) : 99, 92, 84, 99, 92, 86 ms.
- **Diff** : double-clic sur `big/ten_thousand.rs` dans « Modifiés », du clic à la vue côte à côte peinte avec ses
  blocs (double rAF), 6 fois : 116, 126, 126, 125, 107, 118 ms. **Mais le diff est grossier** : `DiffPanel.tsx`
  passe `scanLimit: 500` à `@codemirror/merge`, qui abandonne le diff précis et rend tout le fichier en un bloc
  (« Bloc 1 sur 1 », +9 951 −9 951 au lieu de 200 lignes changées). Mesuré avec la même bibliothèque sous Node :

  | Fichier (une ligne sur 50 changée) | Blocs avec `scanLimit: 500` | Blocs réels | Diff précis |
  |---|---|---|---|
  | 300 lignes | 6 | 6 | — |
  | 1 000 lignes | **1** | 20 | — |
  | 10 000 lignes | **1** | 200 | **66 ms** (médiane, max 80) |

  Dès ~1 000 lignes, un fichier modifié en plusieurs endroits s'affiche comme entièrement réécrit : indexer « le
  bloc » indexe alors tout le fichier. Avec un diff précis, le budget de 100 ms ne serait pas tenu non plus (66 ms de
  diff + ~110 ms de rendu mesurés). Défaut de la Task 4, signalé au contrôleur.

## Terminal : suggestions

**Méthode** (celle de la Task 12) : instance isolée, terminal du cœur ; la ligne (`git checkout`, `pnpm -C ui`)
insérée, 400 ms, puis espace (événement clavier CDP) ; sonde `keydown` de l'espace → `ul[role=listbox]
[aria-label=Suggestions]` dans le DOM (MutationObserver) ; Échap, effacement, 30 fois par ligne.

| Shell | Ligne | p50 | p95 | max |
|---|---|---|---|---|
| PowerShell 5.1 | `git checkout ` | 34,0 ms | **36,2 ms** | 38,1 ms |
| PowerShell 5.1 | `pnpm -C ui ` | 34,2 ms | **35,2 ms** | 35,3 ms |
| Git Bash | `git checkout ` | 34,0 ms | **35,5 ms** | 35,7 ms |
| Git Bash | `pnpm -C ui ` | 34,6 ms | **35,7 ms** | 35,7 ms |

Mêmes chiffres que la Task 12 (36–37 ms) : l'anti-rebond de 30 ms en fait l'essentiel.

## Mémoire

**Ajoutée par la phase, au repos** : même scénario pour la phase 2 (`36b3fbb`, recompilée en release avec son propre
identifiant) et la phase 3 : dépôt de 100 000 fichiers en argument, disposition vierge, aucun fichier ouvert (aucun
serveur), 10 s, palette ouverte et `a` tapé (index de 100 000 chemins construit ; phase 3 seulement), 60 s, octets
privés de l'arbre de processus (`PrivateMemorySize64`). Passages alternés.

| Build | `absinthe.exe` | WebView2 (6) | Total |
|---|---|---|---|
| Phase 2, 3 passages | 7,7 / 8,2 / 7,5 Mo | 210,8 / 218,2 / 216,1 Mo | 218,5 / 226,4 / 223,6 Mo |
| Phase 3, palette utilisée, 2 passages | 26,4 / 26,0 Mo | 222,5 / 215,7 Mo | 248,9 / 241,7 Mo |
| Phase 3, palette jamais ouverte | 8,5 Mo | 171,4 Mo | 179,9 Mo |

- Cœur : **+18 Mo**, stable, c'est l'index des 100 000 chemins (sans palette, le cœur reste à 8,5 Mo, statut Git
  compris). Interface : +4 Mo en moyenne, sous le bruit de WebView2 (±25 Mo d'un passage à l'autre). Total ≈ **+22 Mo**
  (245 contre 223 Mo) : budget tenu, sans grande marge.

**IDE + serveurs, ce dépôt** (scénario de `phase2-windows.md` : `ABSINTHE_PERF=1`, `ABSINTHE_PERF_FILE=status.rs`,
`StatusBar.tsx` ouvert 5 s après, `app_memory` toutes les 10 s pendant 4 min, disposition vierge, projet de confiance) :

| Groupe | Phase 3 (4 min) | Phase 2 (`phase2-windows.md`) |
|---|---|---|
| rust-analyzer (+ serveur de macros) | **3 107 Mo** | 2 893–2 924 Mo |
| vtsls | 445 Mo | 424–426 Mo |
| tailwindcss-language-server | 319 Mo | 325–326 Mo |
| Interface | 199 Mo | 205–206 Mo |
| IDE | 10 Mo | 8–9 Mo |
| **Total hors rust-analyzer** | **973 Mo** | ~965 Mo |
| Total | 4 082 Mo (pic 4 476) | 3 861–3 889 Mo (pic 4 133–4 154) |

- Hors rust-analyzer (budget de l'auteur) : **973 Mo**, +8 Mo, tenu.
- rust-analyzer : +190 Mo. Même version livrée ; le workspace a grossi (crates `absinthe-git`, `-project`,
  `-search` et leurs dépendances : `ignore`, `grep-*`, `nucleo`…) et il les analyse. Suivi à part, comme décidé.

## ADR 0006 : terminal 50 Mo

**Méthode** (celle de la Task 11) : build release, `ABSINTHE_PERF=1`, projet du scratchpad sans serveur, un
terminal PowerShell ouvert par le cœur ; `Clear-Host; cmd /c type big50.txt; echo FINI` (52 428 800 octets,
`scripts/perf/gen-50mb.mjs`) ; « gel max » de la barre d'état remis à zéro juste avant, lu après `FINI` par CDP.
Fenêtre visible, WebView2 avec `--disable-features=CalculateNativeWinOcclusion --disable-renderer-backgrounding
--disable-background-timer-throttling`. Deux instances, 5 passages chacune **dans le même terminal**, 5 s entre deux.

| Passage dans le terminal | 1 | 2 | 3 | 4 | 5 |
|---|---|---|---|---|---|
| Instance A : gel max | **17 ms** | 33 ms | 133 ms | 117 ms | 200 ms |
| Instance B : gel max | **17 ms** | 50 ms | 117 ms | 117 ms | 233 ms |
| Processeur juste avant (WMI) | 17 / 27 % | 31 / 24 % | 16 / 21 % | 15 / 19 % | 46 / 58 % |

- Durée 37,3–37,6 s (39,7–40,4 s au 5ᵉ passage) ; la dernière ligne `00655359 …` précède toujours `FINI`.
- **Budget non tenu, verdict provisoire** : médiane 117 ms, max 233 ms, 6 passages sur 10 au-dessus de 100 ms, mais la
  machine n'était **pas au repos** (processeur à 17–58 %, 46–58 % juste avant le 5ᵉ passage, voir le tableau) alors que
  la mesure le demandait : à refaire sur machine au repos avant de conclure.
- Ce n'est pas seulement la charge de la machine : dans les **deux** instances, le gel croît avec le numéro du
  passage dans le même terminal (17 → ~200 ms), et le premier passage d'un terminal neuf tient le budget (17 ms, comme
  les 25 et 33 ms des phases 0 et 1, mesurées une seule fois sur un terminal neuf). Piste : le défilement arrière
  d'xterm.js plein (chaque passage y ajoute 655 360 lignes, il en garde les dernières) rend chaque écriture plus chère
  à la longue, ou la sortie précédente se termine encore pendant le passage suivant (processeur à 46–58 % juste avant
  le 5ᵉ). À vérifier en Phase 7 (fluidité) : même mesure avec `scrollback` réduit, et le processeur de WebView2 entre
  deux passages.
- Task 11 avait vu 80–225 ms sur une machine chargée : cohérent avec ces passages répétés.

## Réserves

- Frappes et clics injectés par CDP : pas de file d'événements Windows ; la latence réelle est un peu plus élevée.
- Mesures sur l'écran 60 Hz : les sondes « double rAF » (palette) ont un plancher de ~29 ms au p95 ; sur l'écran
  120 Hz, ~14 ms.
- Une ouverture de l’instance (sur une douzaine) est restée sans WebView2 (fenêtre créée, aucun processus `msedgewebview2`,
  CDP fermé) ; relancée, elle a démarré normalement. Non reproduit.
- Fermer un terminal Git Bash inactif, à l'invite, après les essais de suggestions a demandé « Une commande est en
  cours : elle sera arrêtée » (le terminal PowerShell, non) : le lanceur de Git Bash a toujours un enfant. Corrigé
  dans la vague de corrections de fin de phase : un enfant unique qui est une autre copie du programme du shell (le
  lanceur de Git Bash) compte pour le shell ; l'intégration n'ajoute qu'un avertissement (`Running`), jamais n'en
  retire.
- Non mesuré : `rust-lang/rust` (facultatif, auteur) ; la mémoire de la phase sur le Mac ; le filtrage de la palette
  sur l'écran 120 Hz (il trancherait la part du plancher de la sonde double rAF) ; le défilement de l'Historique (pris
  de la Task 5, non refait).
- Palette, budget « frappe → fichiers filtrés < 30 ms p95 » (conception §10) : non tenu avec la sonde double rAF sur
  un écran 60 Hz (plancher ~29 ms au p95) ; formulation à décider par l'auteur, comme pour la frappe en phase 1. Aucun
  budget n'est changé ici (l'ADR 0006 ne couvre pas ceux de la phase 3).
