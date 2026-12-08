# Phase 7, tâche 4 : dette reportée

Sources : les lignes `minor (deferred)` et « Parked (phase 7 Task 4) » des registres
`.superpowers/sdd/2026-12-02-phase{2,3,4,6}-*/progress.md`, les mineurs laissés par la revue finale de la phase 2
(`final-fix-report.md`) et les commentaires `shortcut:` du code (aucun `ponytail:`). La phase 5 n'a pas de registre : rien
à reprendre. Le registre de la phase 1 est hors champ (le plan dit « phases 2 à 6 »).

Chaque point est **corrigé** (commit) ou **fermé** (raison écrite). Un `shortcut:` dont la condition de mise à niveau
n'est pas arrivée est fermé tel quel, sans réécriture. Renvois : **T1** fidélité, **T2** complétion, **T3** fluidité,
**4b** parcours complet (tâches de la phase 7) ; **AV** = `docs/a-verifier.md` (passage manuel de l'auteur).

Raison commune « fenêtres de confiance » : toutes les fenêtres exécutent le code de l'IDE (les panneaux de plugins sont
isolés, sans accès aux commandes) ; un durcissement qui ne protège que contre une fenêtre malveillante est fermé.

## Phase 2

| Point | Issue |
|---|---|
| T3 « Garder ma version » envoie un `didChange` de version inchangée | **Corrigé** (`15b6838`) : plus de `didChange` quand le texte ne change pas. |
| T3 `open_doc` concurrent pendant `attach` → `lsp: null` jamais réessayé | Fermé : deux ouvertures du même fichier dans les quelques ms de l'attache ; rouvrir l'onglet rattache. |
| T3 erreurs de lecture de `languages.toml` autres que « absent » avalées | Corrigé avant : `lsp.rs create` rend l'erreur, montrée dans « Sortie ». |
| T3 `lsp_send` après `ClientGone` réenregistre une fenêtre morte | Fermé : les messages vers une fenêtre fermée sont perdus sans effet ; borné par les fenêtres ouvertes. |
| T3 F12 vers un fichier refusé attend 10 s | Fermé : le refus s'affiche tout de suite ; seule une promesse invisible attend. |
| T3 `core.lspDiagnostics()` sans `catch` | **Corrigé** (`5982523`). |
| T3 complétion et signature sans entrée visible | **Corrigé** (`5982523`) : dans la palette (catégorie Langage), avec leurs raccourcis. |
| T3 diagnostics gardés après un plantage jusqu'à la nouvelle publication | Fermé : voulu (pas de liste vide qui clignote pendant le redémarrage) ; un serveur qui reste en échec efface les siens (`set_state`). |
| T3 pas de test de l'ordre de la colle Tauri ; `toDiagnostics` si la clé n'a pas de `@` | Fermé : remarque de couverture ; toutes les clés ont un `@` par construction (`id@racine`, `cargo@racine`). |
| T3 `lsp_lines` : confinement lexical (lien suivi) | Fermé : voulu, comme l'explorateur et l'éditeur (paquets liés, espaces de travail pnpm) ; fenêtres de confiance. |
| T3 `lsp_lines` sans plafond, panneau Références sans plafond de lignes | Fermé : borné par les résultats du serveur ; fichiers du projet. |
| T3 l'assainisseur garde `img` et `class` | Fermé : images distantes bloquées par la CSP ; une classe ne restyle que la carte de survol d'un serveur que l'utilisateur lance. |
| T4 modifications `changes` non versionnées sans contrôle de fraîcheur | Fermé : le cœur revalide plages et chevauchements sur le texte du moment, tout ou rien. |
| T4 casse du chemin → second document pour le même fichier | Fermé : URI normalisées (lettre de lecteur) ; aucun serveur livré n'écrit une autre casse. |
| T4 `showMessage` perdu sans éditeur / type 4 | **Corrigé** (`15b6838`) : toujours écrit aussi dans « Sortie » du serveur. |
| T4 test `apply_edit_answer` sans l'ordre `didChange` avant la réponse | Fermé : remarque de couverture (l'acteur du serveur traite dans l'ordre). |
| T4 actions « commande seule » non annoncées ignorées sans retour | **Corrigé** (`5982523`) : « Correction non appliquée : commande non prise en charge ». |
| T4 vérification `keep_open` et fermeture sous deux verrous | Corrigé avant (revue finale phase 2) : `release_unless` sous un seul verrou. |
| T4 échec de `pull_updates` arrête la boucle | Corrigé avant (revue finale phase 2) : `applyLocally(...).catch(() => false)`. |
| T4 fenêtre qui ne peut appliquer sa part → modification à moitié appliquée | Fermé : signalée à l'utilisateur ; `shortcut:` de `applyEdit.ts` gardé. |
| T4 même fichier ouvert dans deux divisions : la modification va dans l'autre, Ctrl+Z inopérant | **Corrigé** (`5982523`) : appliquée dans l'éditeur qui l'a demandée. |
| T4 modifications venues du serveur : liste des non-enregistrés perdue, non annulables | Fermé : elles suivent une commande choisie ; l'onglet modifié s'ouvre et se voit. |
| T4 clic sur l'ampoule avec la carte de survol ouverte applique sa première correction | **Corrigé** (`5982523`, `930ecfc`) : l'ampoule ouvre toujours la liste, et la referme si elle est déjà ouverte, sans appliquer la correction surlignée. |
| T5 bannière « n'est pas installé » pour un serveur arrêté avant `initialize` | Corrigé avant : message « s'est arrêté avant d'être prêt ». |
| T5 journaux diffusés toutes les 200 ms à toutes les fenêtres | Fermé : lots de 200 ms, seulement s'il y a des lignes ; aucun coût mesuré (ADR 0006). |
| T5 diagnostics recalculés 4 fois, liste « Problèmes » non virtualisée | Fermé → T3 (mesures de fluidité) : aucun gel mesuré à ce jour. |
| T5 fusion `appendNew` peut perdre une ligne répétée ; tampon précoce après un rejet | Fermé : ne joue que sur les quelques ms entre l'abonnement et la première lecture. |
| T5 écart de 16 px après les onglets ; accent d'avertissement clair | Fermé → T1 (fidélité). |
| T5 effacement de ligne laisse le texte après le curseur ; commentaire « cmd » | Fermé : il faudrait taper puis reculer le curseur pendant le démarrage du shell. |
| T5 `shell_quote` et les guillemets typographiques ; `\` sous POSIX | Corrigé avant : `absinthe_core::quote` (tests `each_shell_gets_one_word`). |
| T5 `lsp_install` attend la frappe (jusqu'à ~15 s) | Fermé : voulu (le terminal est montré tout de suite, la fenêtre le focalise une fois la commande tapée). |
| T5b mise à jour sans empreinte publiée (taplo) non signalée | Fermé : le journal de la mise à jour l'écrit ; GitHub publie désormais l'empreinte des fichiers de version. |
| T5b `script.output()` sans délai ni annulation ; état « occupé » perdu au changement d'onglet | Fermé : un second clic attend le premier (`MODULE_CHANGE`) sans dégât ; une connexion morte finit par expirer. |
| T5b boutons de Modules avec un serveur `source = user` | Fermé : sans effet nuisible ; `languages.toml` de l'utilisateur prime, comme documenté. |
| T5b serveur livré manquant : pas de bannière, ✗ dans la barre d'état | Fermé : seul un paquet abîmé y mène ; le ✗ donne le message. |
| T5b vérification de chaîne Rust aussi pour un rust-analyzer déclaré | Fermé : lui aussi a besoin de la chaîne. |
| T5b survol JSON/TOML sans schémas | **Corrigé** (`865783f`) : schémas SchemaStore livrés (`package.json`, `tsconfig*.json`, `jsconfig*.json`, `.eslintrc.json`, `.prettierrc.json`, `Cargo.toml`), servis hors ligne au serveur JSON et à taplo. Revue de la tâche 2 (`1492f5e`) : le serveur JSON demande chaque schéma au cœur (livré, ou fichier local du projet ; jamais un partage `file://hôte/…`, qui envoyait l'empreinte NTLM) ; taplo, sans réglage pour couper ses téléchargements, passe par un proxy local qui refuse tout, et ses schémas sont coupés en mode restreint. Limite gardée : dans un projet de confiance, taplo lit lui-même un schéma `file://…` nommé par un `#:schema` ou par le `.taplo.toml` du projet, partages compris. Revue 2 : ce proxy n'était pas passé par le lanceur de l'app (variables perdues) ; corrigé en `f6e6b1a` (la variable d'environnement fait partie de `launch`, transmise en local et par SSH). |
| T5b `node_modules` supprimé à la main avec `.done` présent | Fermé : suppression manuelle dans le dossier de l'app ; « Revenir à la version livrée » répare. |
| T5b tout code non nul de `rustc --print sysroot` → bannière | Fermé : la sortie d'erreur est montrée ; rustup ≥ 1.28 est courant. |
| T5c erreurs de `revealPath` sur la ligne d'erreur du document | Corrigé avant : passent par `useFail`. |
| T5c bulle du bouton Copier en `title` natif | Fermé : élément DOM de CodeMirror (comme l'ampoule) ; → T1 si l'écart se voit. |
| T5c logique de chemin relatif dupliquée | Fermé : hygiène de code, rien de visible. |
| T5c chemins à séparateurs mêlés corrigés dans les menus seulement | Fermé : plus aucun symptôme. |
| T5c révélation d'un chemin hors racine en attente silencieuse | Fermé : un fichier hors projet s'ouvre comme son propre projet (phase 6). |
| T5c QWERTY non US : Ctrl+Maj+7 du commentaire | Fermé : touche physique comme VS Code ; réassignable dans Réglages › Raccourcis ; entrée de menu. |
| T5c aperçu Markdown non sélectionnable | **Corrigé** (`0037bc9`). |
| T5c lignes « boom » dans `pnpm test` | **Corrigé** (`0037bc9`). |
| T6 pas de lots de 200 ms pour la sortie et les diagnostics de Cargo | Fermé → T3 (mesures) : aucun gel mesuré. |
| T6 lecture jusqu'à la fin du tube (petit-enfant sccache) | Fermé : jamais observé ; le serveur sccache détache ses sorties. |
| T6 hors Windows, « Arrêter » ne tue que cargo | Fermé : `shortcut:` de `cargo.rs` (groupe de processus) gardé. |
| T6 portées de macro dans std ignorées ; `locate()` peut viser un autre fichier | Fermé : cas rares, l'erreur reste dans la sortie Cargo. |
| T6 pas de raccourci pour Clippy / Tester / Formater / Arrêter | Fermé : chacune a son entrée visible (barre d'outils du panneau Cargo, palette catégorie Cargo) et se lance au clavier par la palette (Ctrl+Maj+P, sûr en AZERTY), comme toute commande sans touche propre ; la plus fréquente, la compilation, a déjà Ctrl+F9. |
| T6 diagnostics `cargo@` d'un projet fermé ; une exécution arrêtée s'affiche en échec | Corrigé avant pour le premier (`stop_project`) ; fermé pour le second : la sortie finit par « Arrêté ». |
| T6 message Cargo tardif qui ressuscite des diagnostics oubliés | Fermé : seulement en modifiant pendant une compilation ; la suivante remet tout à jour. |
| T6 `stop_all` séquentiel ; course de `stop_project` | Fermé : quitter avec plusieurs Cargo en cours ; borné à 10 s chacun. |
| T6 trou du job Windows avant `Assign` | Fermé : `shortcut:` de `cargo.rs` gardé. |
| T7 plage de remplacement, déduplication, ESLint à chaque frappe | **Corrigé** (`3d0cd0c`, `d7cf73e`, `fedf269`) : chaque élément garde sa plage ; listes des serveurs rangées serveur par serveur (leurs `sortText` ne se comparent pas) ; diagnostics d'ESLint demandés un à la fois par fichier, le dernier texte redemandé à la réponse. Doublons : un libellé déjà donné par un serveur précédent est laissé (dans le cœur, déjà avant). La liste de Tailwind (19 000 éléments) n'est plus copiée trois fois par le cœur : 370 → 100 ms. Revue de la tâche 2 (`a527475`) : plages réelles des serveurs (Tailwind après `hover:`) filtrées sur ce qui a été tapé ; un `-` dans une classe garde la liste ; imports résolus tard laissés si le texte a changé entre-temps. |
| T7 routes Next (interception, `pages/_x`, tests, app sans `next.config`) | Fermé : cas marginaux d'affichage du panneau Routes. |
| T7 `setShown` à chaque changement de disposition | **Corrigé** (`0037bc9`) : nouvel état seulement s'il change. |
| T7 `role=listitem` sur un bouton (Routes) | Fermé → T3 (navigation au clavier et accessibilité partout). |
| T7 pas de modèle de confiance | Corrigé avant : mode restreint (phase 3, tâche 14). |
| T7 `tsdk` de monorepo choisi par le premier fichier ; Prettier 8 s | **Corrigé** (`ab71592`) pour le `tsdk` : le TypeScript d'un paquet (`ui/`, `packages/web/`) est trouvé même ouvert depuis la racine ; fermé pour Prettier : limite de formatage d'un très gros fichier, l'erreur est montrée. |
| Explorateur : exécution Cargo dans une fenêtre qui se ferme | Fermé → 4b (vérification manuelle). |
| Contrôleur (après `e8ebf64`) : création en ligne dans l'arbre au lieu de la boîte de saisie ; raccourcis Nouveau fichier / Nouveau dossier | Fermé → T3 (déplacé dans la tâche 3, fluidité, par décision du coordinateur). |
| T8 `windows-sys` peut-être inutile ; seul le premier saut embarqué a un délai ; aperçu Slint non joué | Fermé : `windows-sys` sert (`status.rs`) ; `shortcut:` de `channel.rs` gardé ; aperçu → AV. |
| T9 fichier des points d'arrêt sans version ; décalage CRLF non testé ; bit exécutable du `.vsix` sur macOS | Fermé : version ajoutée au premier changement de format (champs `serde(default)`) ; macOS → AV (« codelldb sur macOS »). |
| T10 événements Debug* à toutes les fenêtres ; écarts de maquette | Fermé : filtrés par la fenêtre ; maquette → T1. |
| T10 renommer / supprimer laisse les points d'arrêt sous l'ancien chemin | **Corrigé** (`9029541`) pour le renommage ; fermé pour la suppression (corbeille : le fichier peut revenir, ses points d'arrêt restent supprimables dans le panneau). |
| T10 pas d'exécution RED notée ; configuration Rust de la barre de titre ; console qui mêle les sessions | Fermé : couverture ; non reproduit → 4b. |
| T10 `save_closed` peut perdre une entrée plus récente | Corrigé avant (revue finale phase 2, m1). |
| T10 `debug_approve` accepte toute empreinte | Fermé : fenêtres de confiance. |
| T11 verrou `SYSTEM` empoisonné à jamais | **Corrigé** (`b28e162`). |
| T11 `didChangeConfiguration` à chaque serveur avec réglages ; scripts de mesure | Fermé : voulu (chacun relit les siens) ; scripts de banc hors app. |
| T11 bulle de mémoire non comparée à la maquette | Fermé → T1. |
| Revue finale m2 (`debug_request` sans contrôle de fenêtre) | Fermé : fenêtres de confiance. |
| Revue finale m4 (`open_doc` sans `attach` pour un document resté ouvert) | Fermé : correctif plus risqué que le défaut (raison de `final-fix-report.md`). |
| Revue finale m5 (canaux jamais libérés) | Fermé : borné par le nombre d'ensembles de serveurs, petit. |
| Revue finale m6 (couverture des panneaux de débogage) | Fermé : remarque de couverture. |

## Phase 3

| Point | Issue |
|---|---|
| T1 `find_git` ignore un chemin utilisateur faux ; sonde sans délai ; parcours du `PATH` synchrone ; `NotFound` ambigu ; nom de distant coupé au premier `/` ; séquenceur multi-commits lu « Clean » | Fermé : `gitPath` ne se règle qu'à la main dans `settings.json` et le Git du système prend le relais ; le reste n'a pas de symptôme ; `shortcut:` de `refs.rs` gardé. |
| T1 `under_git` ignore `GIT_CEILING_DIRECTORIES` | Fermé : variable posée par les tests, pas par les utilisateurs. |
| T2 code Unix jamais compilé ; `git am --continue` non testé ; cherry-pick vide | Corrigé avant pour la compilation (builds macOS de l'auteur, `62cc967`, `cc216d0`) ; fermé pour le reste (l'utilisateur passe le commit vide). |
| T3 masquage de mot de passe ; `begin()` après fermeture ; magasin Git non testé ; couleurs Git de l'explorateur | Corrigé avant pour le masquage (règle du dernier `@`) ; fermé pour le reste (bloqué par `repo_of`, couverture, → 4b). |
| T4 garde d'index non atomique ; surlignage des lignes insérées ; diff restauré hors projet ; `text=auto` ; écrans non vus | Fermé : cas rares sans perte ; écrans → 4b. |
| T5 historique relu après chaque écriture | Fermé : condition (« si ça se voit sur de gros dépôts ») pas arrivée. |
| T6 fil de lecture par tâche finie ; titre d'un onglet de tâche restauré ; Maj+F10 dans l'éditeur | Fermé : coût nul mesuré ; titre cosmétique ; Maj+F10 = convention Windows du menu contextuel (`keepsShiftF10`). |
| T7 seconde lecture ; binaire au plafond ; FF/U+2028 ; plafonds ; liste non virtualisée ; Alt+C/W/R sur macOS | Seconde lecture fermée (mesurée sous budget, `task-13-report`) ; liste virtualisée avant (revue finale phase 3) ; **Alt+lettre sur macOS corrigé** (`0037bc9`, puis `5e6f781` : la lettre de la disposition, lue par `keyCode` comme CodeMirror, et non la position QWERTY ; test AZERTY) ; le reste fermé (cas rares). |
| T8 surlignage NFD ; mémo de la palette ; symbole sans plage ; commandes d'éléments absentes | Fermé : `shortcut:` de `files_index.rs` gardé ; absences voulues. |
| T8b panneau latéral rouvert à la largeur de maquette ; glisser réel ; chemins ignorés plafonnés | Fermé : → 4b ; `shortcut:` de `status.rs` gardé. |
| T9 Ctrl+S / recherche dans le champ de recherche de CodeMirror | Corrigé avant (revue finale phase 3, I3). |
| T9 « Ctrl+1 » accepté en AZERTY mais inerte ; touches Alt de complétion macOS ; enregistrement Ctrl+F par CDP seulement | Fermé : l'enregistreur prend le caractère produit (sur AZERTY la touche 1 donne « & ») ; touches en plus sans effet nuisible ; couverture. |
| T10 annulation avant `deps_check` ; écrans non vus ; conseil corepack | Fermé : → 4b. |
| T10 `build/absinthe` de `target/` à 72 Go | **Corrigé** (`b28e162`) : cause trouvée, la bibliothèque de l'app était aussi produite en `staticlib` (≈ 810 Mo par empreinte) et `cdylib`, inutiles hors mobile. |
| T11 nonce de PS1 hérité ; `__AbsintheEnter` ; `P;Cwd=` non signé ; tests manquants ; gel de 50 Mo ; shells testés par unité | Fermé : l'intégration ne peut qu'ajouter un avertissement « en cours » (règle B2), une marque forgée ne retire rien ; gel de 50 Mo → T3 ; shells → AV. |
| T12 citations lâches de `extending` ; filtre de commentaires de F21 ; pwsh macOS / fish | Fermé : sans symptôme ; → AV. |
| T14 N1 dossier de confiance injoignable au démarrage ; N2 ; N3 | Corrigé avant pour N1/N2 (`resolve_pending`, résolution paresseuse) ; doublon d'entrée sans effet (`revoke` retire toutes les entrées couvrantes) ; N3 passé (une seule fois). |
| T14 N4 dossier de débogage derrière un lien ; N5 confiance de Prettier sur la racine | Fermé : la racine couvre tout fichier du projet. |
| T14 N6 porte des dépendances non testée | Corrigé avant (revue finale phase 3, I4). |
| Parqué B2' enfant homonyme pris pour le lanceur | Fermé : WSL `bash.exe` lancé depuis Git Bash, etc. ; rare. |
| Parqué B1 bornes de test 40/60/80 ms | Fermé : les machines de test varient ; budget mesuré. |
| Parqué marge vs panneau : configurations de diff différentes | Fermé : cosmétique. |
| Parqué `@` dans le chemin d'une URL | Fermé : affichage seulement, aucune fuite. |
| Parqué B3 diff de ≥ 32k lignes retombé sur l'ancien diff, sans bannière | **Corrigé** (`d45f205`) : un symbole seulement pour les lignes des deux côtés ; la limite passe à ~63k lignes communes, au-delà de la bannière de 50 000 lignes. |
| Parqué B4 liste virtuelle (focus, hauteur, aria) | Fermé → T3 (focus clavier partout). |
| Parqué B5 partage de confiance hors ligne : 3 s par ouverture | Fermé : partage réseau de confiance débranché seulement. |
| Parqué B7 correction de largeur non testée | Fermé : aucune casse observée. |

## Phase 4

| Point | Issue |
|---|---|
| T1 M5 lanceur `codex.cmd` sans shell | Fermé : les adaptateurs sont des modules npm lancés par le Node livré ; Codex réel → AV. |
| T1 M3 réponses tardives en blocs « autre » | Fermé : agent qui répond après l'abandon de l'IDE ; rare. |
| T1 M6 masquage des traces ; traces mêlées | Fermé : trace de diagnostic, désactivée par défaut. |
| T1 test `full_turn` qui veut git ; refus en événement brut ; chargement raté | Fermé : couverture, sans symptôme. |
| T2 copie hors Git sans fichiers cachés | Fermé : `shortcut:` de `copy.rs` gardé. |
| T2 revue m1 `count` : sortie illisible lue « 0 commit » | **Corrigé** (`d45f205`) : erreur, donc confirmation demandée, jamais de perte silencieuse. |
| T2 revue m3 lien non suivi copié dans la copie de session | **Corrigé** (`aa74a05`) : un lien n'est jamais lu au travers (une clé hors projet n'entre pas dans la copie). Le test se saute sans droit de créer un lien (cette machine Windows) : il tourne sur macOS. |
| T2 revue m2, m4, m5, m6, m7, m8, m9, m10 ; re-revue (copie Folder d'un dépôt né, `--literal-pathspecs`) | Fermé : fuites et cas de récupération après plantage sans perte de données ; m5 et m10 = fenêtres de confiance ; le reste sans symptôme. |
| T2 échec git : documents non enregistrés laissés de côté ; repli non testé | Fermé : fail-closed (rien d'ignoré n'entre). |
| T3 fichier texte avec saut de page vu binaire ; région « Theirs » rejetée qui revient | Fermé : cas rares sans perte (fichier proposé entier). |
| T3 revue M1 `\r\r\n` ramené à une ligne par `lf()`, bloc accepté sur la mauvaise ligne | **Corrigé** (`4f85326`) : un texte de l'utilisateur avec `\r\r\n` est proposé entier ; un `\r` isolé ne rend plus CRLF les lignes insérées dans le texte du cœur (`\n` seul). Un `\r` seul compte une ligne partout (diff, ropey, CodeMirror) : il n'entre pas dans `OTHER_BREAKS`. |
| T3 revue M2 `ApplyPlan::apply` panique sur un texte plus court | Fermé : seul appelant, `plan_undo`, l'applique à son propre `expect`. |
| T3 revue M3 fichiers vides appariés en renommage | Fermé : accepter ce « renommage » écrit le fichier vide et met l'ancien à la corbeille, le résultat des deux propositions séparées. |
| T3 revue M4 deux blocs de même id dont un en conflit | Fermé : penche vers le refus (« vous l'avez aussi modifié »), rien n'est écrit ; deux blocs identiques, rare. |
| T3 revue M5 id différent selon que le diff dépasse son délai | Fermé : un bloc rejeté ne revient que si un même fichier passe tantôt sous, tantôt au-dessus de 200 ms ; aucune perte. |
| T3 revue M6 délai partagé, fusion sans délai | Fermé : la fusion ne court qu'une fois les deux diffs passés sous le délai ; aucun gel mesuré (→ T3). |
| T3 revue M7 tests manquants (insertions au même point, fin sans saut de ligne, `\r` seul, binaire des deux côtés) | Fermé : couverture ; les fins de ligne sont couvertes par le test de `4f85326`. |
| T3 revue M8 `FileSummary` sans `from` pour un renommage | Fermé : la liste montre le nouveau chemin avec l'état « renommé » ; la proposition ouverte porte `from` et `to`. |
| T4 prompt sous `.claude/` redemande confirmation ; règle non journalisée ; glob `a&x` dans un `.cmd` ; arbre parcouru à chaque lancement ; destination de déplacement non lue ; Bun ; `~chiffre` trop large ; `.cmd` + glob | Fermé : tous penchent vers « demander » ; parcours mesuré (~60 ms) ; `shortcut:` gardés. |
| T4 gardes sensibles à la casse sur macOS | **Corrigé** (`aa74a05`) : comparaisons sans casse sur macOS comme sur Windows. |
| T4 revue : `locate` lexical (lien dans la copie vers l'extérieur) | Corrigé avant (`aae2af6`) : chemin résolu composant par composant. |
| T4 revue : règles `fetch` jamais vraies ; `wild` exponentiel | Fermé : inertes = côté sûr (on demande) ; motifs écrits par l'utilisateur, tailles réalistes. |
| T4 revue : deux `prompt` simultanés ; `max_active` dépassé par deux créations simultanées | Fermé : deux envois ou créations dans le même instant depuis deux fenêtres ; dépassement d'une session au plus, rien d'écrit chez l'utilisateur (copie de session). |
| T4 revue : lancement raté (attente de 2 s, session fantôme après un plantage) ; `shutdown` n'empêche pas un lancement | Fermé : attente sans effet ; le fantôme suppose un plantage de l'IDE pendant le lancement et se ferme comme une autre session ; le job Windows / groupe de processus ferme l'agent à la sortie. |
| T4 revue : `cancel` sans décision « annulée » au journal ; messages gardés en mémoire jusqu'à l'entrée suivante | Fermé : la carte disparaît, seul le journal est incomplet ; un message d'agent fait quelques Ko. |
| T4 revue : `settings.local.json` demandé alors qu'ignoré ; empreintes sans les scripts des crochets | Fermé : la question en trop penche vers « demander » ; un script changé vit dans un dépôt dont la configuration a été acceptée (limite notée). |
| T4 revue : formes de modification multi-fichiers (`changes` de Codex) | Fermé → AV (adaptateurs réels). |
| T5 revue M1 acceptation d'un fichier entier qui écrase un fichier créé entre-temps par l'utilisateur | **Corrigé** (`4c9cf56`) : la proposition de ce fichier est recalculée juste avant l'écriture ; si son id a changé, rien n'est écrit (« la proposition a changé »). |
| T5 revue M2 `proposals_file` lit tout chemin donné par la fenêtre | Fermé, déjà gardé : le chemin passe d'abord par `SessionManager::files`, dont `bases` et `current` refusent un chemin absolu ou avec `..` (`rel`) ; le fichier de l'utilisateur n'est lu qu'après. Test ajouté (`7385365`). |
| T5 revue M3 deux rejets simultanés, l'un perdu | **Corrigé** (`4c9cf56`) : étendu et écrit sous le verrou. |
| T5 revue M4 annonce de confiance retardée ; session en démarrage non arrêtée | **Corrigé** (`4c9cf56`) pour le retard : les agents s'arrêtent en tâche de fond ; fermé pour le démarrage : l'envoi suivant est refusé (`require_trust` avant chaque envoi). |
| T5 revue M5 (= report T8 M6) région acceptée laissée si l'édition locale échoue | Fermé : marque d'affichage sur les lignes de l'utilisateur, effacée à la fermeture de la session ; aucun texte changé. |
| T5 revue M6 racine canonique ≠ racine du document (lecteur `subst`, casse) | Fermé : affichage seulement ; l'acceptation repart du document. |
| T5 re-revue : avis hors copie sans plafond de chemins | Fermé : les commandes qui écrivent beaucoup (`npm install`, générateurs) tournent dans un terminal, qui coupe l'avis. |
| T5 re-revue : lot `AgentLog` sans plafond | **Corrigé** (`4c9cf56`) : chaque lot envoyé est coupé à `LOG_CAP`, comme le journal gardé. |
| T3 re-revue : annulation refusée après l'acceptation d'un texte de l'agent avec FF ou LS | Fermé : l'annulation est refusée avec son message, rien n'est écrit ; le texte accepté reste, modifiable à la main. |
| T3 re-revue : région sans modification de l'agent (`inside` vide) → ancien id | Fermé : un bloc rejeté peut revenir dans ce cas limite ; aucune perte, le rejeter à nouveau suffit. |
| T4 re-revue 2 : configuration ignorée écrite dans la copie par une commande | Fermé : les outils d'édition sont gardés, seule une commande peut l'écrire ; une commande permise par une règle « Toujours » qui lance des scripts du projet exécute déjà du code arbitraire, un examen ne la contiendrait pas. |
| Report T7 M10 : Renommer / Arrêter / Clore sans entrée visible | Corrigé avant (`dc65e27`) : groupe « Agents » de la palette. |
| Synchro : un fichier gardé de la copie lu au travers d'un lien | **Corrigé** (`3496f80`) : `user_changes` saute les liens, comme `Snapshot::take` (test qui se saute sans droit de lien). |
| T5 pas d'avis hors copie pendant une commande de terminal ; `prune` avec le git du `PATH` ; `GIT_*` hérités | Fermé : `shortcut:` de `outside.rs` gardé ; variables posées seulement si l'IDE est lancé depuis un tel shell. |

## Phase 6

| Point | Issue |
|---|---|
| Commandes et thème des plugins rafraîchis dans une seule fenêtre ; `.staging` partagé ; temps des fonctions hôtes compté | Corrigé avant : deuxième passe de la phase 6 (fusion `0f252a1`). |
| Aperçu d'import ; racine d'un disque ; CSP des panneaux ; choix en attente à la fermeture ; diagnostic ; langage en double | Corrigé avant : `bf1792a`. |

## Commentaires `shortcut:` du code

Fermés, condition pas arrivée (rien n'a été mesuré ou signalé qui la déclenche) : `crates/agents/src/journal.rs` (×3),
`rules.rs`, `spec.rs`, `workspace/copy.rs`, `workspace/mod.rs` (×2), `workspace/snapshot.rs` ; `crates/core/src/document.rs`,
`fs.rs` ; `crates/dap/src/session.rs` (×3) ; `crates/db/src/sql.rs`, `tls.rs` ; `crates/docker/src/logs.rs` ;
`crates/git/src/refs.rs`, `status.rs` ; `crates/lsp/src/channel.rs`, `prettier.rs`, `resolve.rs` (taille montrée), `root.rs` ;
`crates/project/src/deps/mod.rs`, `detect/cargo.rs`, `detect/compose.rs` ; `crates/remote/src/connection.rs`, `fs.rs`
(×2), `inspect.rs`, `search.rs`, `watch.rs` ; `crates/search/src/files_index.rs`, `lib.rs` (mesurée sous budget) ;
`src-tauri/src/agents.rs` (×2), `agents/outside.rs`, `cargo.rs` (×2), `db.rs` (×2), `docker.rs`, `projects.rs`,
`status.rs`, `terminals.rs`, `windows.rs` (Linux pas visé) ; `ui/src/agents/MessageList.tsx`, `agentsStore.ts`,
`dock/sync.ts`, `docker/dockerModel.ts`, `lsp/applyEdit.ts`, `lsp/clients.ts`, `lsp/runnables.ts` (×2),
`markdown/MarkdownPreview.tsx` (×2), `settings/McpSettings.tsx`, `workbench/keybindings.ts`.

Copies locales de cscl-ui (`ui/src/lib/AppModal.tsx`, `Segmented.tsx`, `Tooltip.tsx`, `MarkdownPreview.tsx`) : fermées,
pas de changement de cscl-ui sans l'accord de l'auteur (règle du registre de la phase 7).

| Commentaire | Issue |
|---|---|
| `crates/core/src/project.rs` « canonicaliser au durcissement de la phase 6 » (condition arrivée) | **Fermé par décision** (`c210011`) : lexical voulu (liens vers des paquets, espaces de travail) ; le commentaire dit maintenant pourquoi. |
| `ui/src/dock/GroupActions.tsx` « MenuEntry n'a pas de champ shortcut » | **Supprimé** (`c210011`) : périmé depuis cscl-ui 2.2.0, les entrées ont leurs raccourcis. |

## Phase 7, revue de la tâche 2

| Point | Issue |
|---|---|
| `toSnippet` : `\}` et `#{` littéraux pris pour des champs | **Corrigé** (`a527475`). |
| « Une fois par mot de classe » : chaque `-` d'une classe Tailwind redemandait la liste | **Corrigé** (`a527475`) : `validFor` accepte `-` quand la liste a des libellés à tirets. |
| Titre répété dans le message du délai de 60 s | **Corrigé** (`f73e5cf`). |
| Commentaire périmé de `extensions.ts` | **Corrigé** (`a527475`). |
| Texte Apache-2.0 des schémas absent | **Corrigé** (`75ba1ac`) : `servers/schemas/LICENSE`, repris dans `THIRD_PARTY_LICENSES.md`. |
| Documentation de l'élément choisi coupée par la liste (vue en pilotant l'éditeur) | **Corrigé** (`7aa7b0d`). |
| Coût de la liste Tailwind (~2 Mo) dans la fenêtre (IPC, lecture) non mesuré | Fermé → T3 (mesures de fluidité). |
| Tailwind sur macOS : cause de l'échec non confirmée | Fermé → AV (il faut un Mac ; la sortie d'erreur réelle est montrée). |
