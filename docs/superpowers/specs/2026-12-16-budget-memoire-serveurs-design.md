# Budget mémoire des serveurs de langage — conception

Statut : validée (2026-12-16), réalisée avec les écarts en fin de document

## Pourquoi
Avec « Mémoire visée » réglée à 4 Go, Absinthe monte à 13 Go. Le réglage est une cible **par serveur**, transmise
seulement à rust-analyzer et à tsserver ; les autres serveurs et ce qu'ils lancent (`cargo check`, macros) n'ont aucune
borne, et rien n'est mesuré. L'auteur veut choisir librement la mémoire que prennent les serveurs, sur Windows, Linux et
macOS, **sans perdre la complétion ni les erreurs**.

## Objectifs
- Un seul budget pour **tous** les serveurs de langage et les processus qu'ils lancent.
- Absinthe le fait tenir lui-même, par paliers, sans jamais tuer un serveur dans le dos de l'utilisateur.
- Même comportement sur les trois systèmes.
- Valeur libre (curseur), plus « Sans limite ».

## Non-objectifs
- Les terminaux, les agents, les adaptateurs de débogage et l'IDE lui-même ne comptent pas dans le budget.
- Pas de plafond imposé par le système (Job Objects, cgroups) : absent sur macOS, et il fait planter les serveurs.

## Anti-objectifs
- Une complétion ou des erreurs qui disparaissent sans l'accord de l'utilisateur.
- Un budget qui fait recommencer un serveur en boucle.

## Approches
- **A. Budget global surveillé (retenue).** Absinthe mesure et agit par paliers ; le dernier palier demande.
- B. Partager le budget dans les réglages des serveurs, sans mesurer : clangd, Lua, Python… n'ont pas de réglage de
  mémoire, le budget ne serait pas tenu.
- C. Plafond du système : pas sur macOS, et un serveur au plafond plante.

## Conception
**Mesure.** `status::app_memory` mesure déjà, toutes les 3 s, l'arbre de processus de l'IDE (mémoire privée sous
Windows, `sysinfo` ailleurs). Un seul surveillant pour toute l'application (pas un par fenêtre) attribue chaque arbre à
son serveur grâce à `Lsp::processes()` (pid du serveur → `ServerKey`) et fait la somme.

**Paliers**, appliqués dans l'ordre, chacun seulement si le précédent ne suffit pas :
1. **Partage** (toujours, même sous le budget) : chaque serveur qui tourne reçoit sa part du budget dans ses propres
   réglages — rust-analyzer (`lru.capacity`, threads, cache au démarrage, `-j` de `cargo check`), tsserver
   (`maxTsServerMemory`), et `--max-old-space-size` (via `NODE_OPTIONS`) pour les serveurs Node livrés (eslint, css,
   html, json, tailwind). Part : budget divisé selon le poids habituel du serveur (rust-analyzer et tsserver pèsent plus).
   Un serveur lancé ou arrêté redistribue les parts.
2. **Ménage** (au-delà de 85 % du budget) : un serveur sans aucun document ouvert s'arrête tout de suite au lieu
   d'attendre 10 minutes. Il repart seul à l'ouverture d'un fichier de son langage (déjà le cas).
3. **Frein** (au-delà de 100 %) : `cargo check` passe à un seul cœur, puis ne se lance plus à l'enregistrement tant
   qu'on reste au-dessus. Retour à la normale sous 85 %. Les erreurs de rust-analyzer lui-même restent.
4. **Demande** (toujours au-dessus après les trois paliers) : un avis dans la barre d'état, « Serveurs de langage :
   5,2 Go sur 4 Go », avec « Redémarrer rust-analyzer » (le plus gros) et « Augmenter le budget » (ouvre le réglage).
   Rien n'est redémarré sans ce clic. L'avis ne revient pas avant que la mémoire soit repassée sous le budget.

Hystérésis 85 % / 100 % et mesure lissée sur trois relevés, pour ne pas osciller.

**Réglage.** `lsp_memory_mb` garde son nom (pas de migration) mais devient le total. Un curseur (`gpui_kit` slider, déjà
utilisé par les panneaux de plugins) de 1 à 16 Go par pas de 512 Mo, et « Sans limite » (0 : aucun palier, réglages
par défaut des serveurs). Défaut : 4 Go. Libellé et aide réécrits en anglais et en français.

**Barre d'état.** L'infobulle de mémoire existante ajoute « dont serveurs : x Go sur y Go ».

## Laissé au constructeur
- Les poids de partage par serveur et les paliers de `lru.capacity` (mesurés sur ce dépôt, ajustables).
- Où vit le surveillant (`Shell` paraît le bon endroit : il pousse déjà les réglages aux serveurs).
- Tests : la décision de palier est une fonction pure (mémoire mesurée, budget, état) → actions, testée seule.

## Écarts décidés en écrivant le plan et en réalisant
- Palier 1 sans partage pondéré : rust-analyzer garde la table de `memory::rust_analyzer`, appliquée au total ; tsserver
  garde `maxTsServerMemory` = total. Pas de `--max-old-space-size` pour les serveurs Node : Node plante à sa limite de tas.
- Palier 3 : `-j 1` seulement ; `cargo check` tourne toujours à l'enregistrement, ses erreurs restent (relecture finale).
- Palier 2 : un serveur s'arrête après une minute sans fichier ouvert, pas tout de suite, pour ne pas refaire son index
  quand on ferme le dernier onglet avant d'ouvrir le suivant (relecture finale).
- tsserver ne reçoit jamais moins de 3 Go (son défaut) : en dessous, il planterait en boucle (relecture finale).
- L'avis n'a pas d'état « déjà vu » : couleur et menu restent tant que la moyenne est au-dessus du budget.
- Le curseur va de 0 (« Sans limite ») à 16 Go par pas de 512 Mo : 0,5 Go est donc possible.
- Constaté sur ce dépôt : rust-analyzer seul monte vers 7 Go même réglé au plus bas ; un budget de 1 Go n'y est pas
  tenable, l'avis le dit et propose d'augmenter.
