# Vérifications manuelles en attente

Ce qu’aucun test ne couvre : à faire à la main (souris, macOS, comptes réels).

## Phase 1

- [ ] Déplacer un onglet dans la fenêtre, diviser à droite / en bas, regrouper en onglets
- [ ] Redimensionner ; à l'agrandissement de la fenêtre, l'explorateur et le terminal gardent leur taille
- [ ] Glisser un onglet vers une autre fenêtre (aperçu de dépôt, dépôt au bon endroit)
- [ ] Glisser un onglet sur le bureau → nouvelle fenêtre sous le curseur
- [ ] Échap pendant un glisser → rien ne change
- [ ] Clic droit sur un onglet → « Envoyer vers la fenêtre… » ne liste que les fenêtres du même projet
- [ ] Menu du projet → « Réinitialiser la disposition » : arborescence à gauche (256 px), éditeurs, terminal en bas ; le terminal continue de tourner
- [ ] Disposition restaurée à la réouverture du projet (fenêtres et panneaux)
- [ ] Taille minimale 720 × 480 sur toutes les fenêtres
- [ ] Fenêtre étroite (≈ 760 × 520) : accueil en une colonne, barre d'état allégée, groupes utilisables
- [ ] Fenêtre posée sur le second écran, écran débranché, relance → fenêtre visible sur l'écran restant
- [ ] Deux écrans d'échelles différentes : placement correct des nouvelles fenêtres
- [ ] Barre de titre : boutons de fenêtre dans l'îlot en haut à droite de **chaque** fenêtre
- [ ] Déplacer et redimensionner une fenêtre pendant que la disposition s'enregistre → aucun gel (200 déplacements, le cœur répond en 5 ms)
- [ ] Infobulles : une seule par contrôle (pas d'infobulle native en double), à droite pour la barre d'activité, dessous pour la barre de titre, dessus pour la barre d'état, jamais coupées au bord (fenêtre 760 × 520)
- [ ] Ouvrir un dossier depuis l'accueil ; projets récents filtrables
- [ ] Ouvrir un 2ᵉ projet : choix « Dans cette fenêtre » / « Nouvelle fenêtre »
- [ ] Relancer l'app avec un chemin pendant qu'elle tourne → ouvert dans l'instance existante
- [ ] Arborescence : créer, renommer, mettre à la corbeille (avec confirmation)
- [ ] Explorateur : bouton « Nouveau dossier » → demande le nom
- [ ] Arborescence au clavier : ↑/↓, Début/Fin, →/← (ouvrir, replier, parent), Entrée, F2 (renommer, le focus reste sur la ligne), Suppr (confirmation), Maj+F10 / touche Menu (menu contextuel)
- [ ] Renommer ou supprimer la racine du projet, ou un fichier ouvert → refusé avec un message
- [ ] Accueil : « Ouvrir un dossier » suit le choix « Cette fenêtre / Nouvelle fenêtre »
- [ ] Même fichier dans deux fenêtres, frappes alternées → textes identiques
- [ ] Enregistrer : CRLF et BOM conservés
- [ ] Fichier modifié hors de l'IDE, document propre → rechargé
- [ ] Fichier modifié hors de l'IDE, document modifié → bandeau de conflit, rien d'écrasé
- [ ] Fichier binaire → message clair, pas d'onglet
- [ ] Revenir au texte enregistré → document propre
- [ ] Aperçu Markdown (`Ctrl/Cmd+Maj+V`)
- [ ] `Ctrl+S` juste après une frappe → tout le texte tapé est enregistré, document propre
- [ ] Enregistrer pendant un conflit, ou après une modification externe non vue par la surveillance → refusé, bandeau de conflit, rien d'écrasé
- [ ] Rechargement après modification externe : seule la partie changée est remplacée (curseur conservé ailleurs)
- [ ] Menu « … » d'un groupe d'éditeurs : Enregistrer, Rechercher / remplacer, Diviser vers le bas
- [ ] Fermer une fenêtre qui a une sœur du même projet → ses panneaux passent dans la sœur
- [ ] Fermer la dernière fenêtre d'un projet avec un document modifié ou un processus en cours → confirmation
- [ ] Menu du projet › « Fermer le projet » avec un document modifié → « Fermer le projet quand même ? » ; bouton de fermeture de la dernière fenêtre → même question ; Annuler → rien ne se ferme
- [ ] Dernière fenêtre fermée : Windows quitte ; macOS reste actif, clic sur l'icône du Dock → accueil
- [ ] Terminal ouvert dans le dossier du projet ; plusieurs terminaux
- [ ] `ping` qui continue après déplacement du terminal vers une autre fenêtre
- [ ] 50 Mo affichés sans gel > 100 ms, dernière ligne présente
- [ ] Fermer un terminal où une commande tourne (`ping -n 60`) : croix ou `Ctrl+W` hors du terminal → « Fermer le terminal « powershell » ? » ; Annuler → il continue
- [ ] Dans le terminal, `Ctrl+W/S/F/O` vont au shell ; `Ctrl+Tab`, `Ctrl+Maj+Tab` et `Ctrl+²` restent à l'IDE
- [ ] Barre d'activité : bouton « Nouveau terminal » → un terminal s'ouvre
- [ ] Réglages › « Raccourcis clavier » : liste en lecture seule, libellés du système (`Ctrl+Maj+N` / `⇧⌘N`)
- [ ] Infobulles des boutons (nouvelle fenêtre, nouveau terminal, aperçu) avec leur raccourci

## Phase 2

- [ ] `.slint` coloré par slint-lsp (mots-clés, types, chaînes, nombres), recoloré après une frappe
- [ ] `.slint` : diagnostic souligné (« Cannot convert string to int »), complétion des propriétés, survol
- [ ] `.slint` : F12 vers la déclaration dans le même fichier
- [ ] Rust d'un projet Slint : F12 sur un composant dans `slint! { }` ouvre le `.slint` (bonne ligne ; colonne donnée par slint-lsp, approximative)
- [ ] Rust hors de `slint! { }` : complétion de rust-analyzer seulement (aucun mot-clé Slint)
- [ ] « Aperçu Slint » (œil de la barre d'onglets, menu « … », clic droit, Ctrl+Maj+V) : fenêtre « Slint Live-Preview » de slint-lsp, mise à jour à la frappe
- [ ] Fenêtre d'aperçu : style natif de Slint (pas le design AbsintheIDE) — à juger
- [ ] « Valider (cargo check) » : panneau Cargo, résultat et avertissements
- [ ] Rust d'un projet Slint : rust-analyzer souligne `slint! { }` (« Cannot find requested import "../ui/app.slint" », « Unknown element ») alors que `cargo check` passe (limite des macros procédurales dans rust-analyzer) — à juger
- [ ] IDE tué de force (Gestionnaire des tâches) avec l'aperçu Slint ouvert : aucun serveur ni fenêtre d'aperçu ne reste
- [ ] Aperçu Slint sur macOS (fenêtre native, focus, fermeture avec l'IDE)
- [ ] Projet Slint réel de l'auteur (plusieurs `.slint`, `slint-build` au lieu de `slint!`)
- [ ] Script Node (js-debug livré, Node livré) : F5 sur `app.js` sans configuration → `.absinthe/launch.toml` montré puis écrit, arrêt au point d'arrêt, pile, variables, F10/F11, console (sortie + évaluation), Maj+F5
- [ ] Points d'arrêt : clic dans la marge, F9, menu (supprimer, condition), suivent la frappe (Entrée au-dessus), gardés à la réouverture du projet ; vides tant que l'adaptateur ne les a pas pris
- [ ] Fenêtre rechargée, ou seconde fenêtre du projet fermée, pendant l'arrêt → session intacte
- [ ] codelldb : « Installer » dans Réglages › Modules, puis ▶ › Déboguer de `fn main` (compilation, configuration montrée, arrêt, variables, pas à pas, sortie du programme dans la console)
- [ ] codelldb sur macOS (`.vsix` extrait : bit exécutable, `--port`)
- [ ] Déboguer un test Rust (▶ › Déboguer d'un `#[test]`)
- [ ] Configuration Rust lancée depuis la barre de titre : le binaire n'est pas recompilé avant (pas de `preLaunchTask`) — à juger
- [ ] Rust (rust-analyzer livré) : soulignés + carte d'erreur, complétion, survol, signature, F12, Maj+F12 (fichiers fermés compris), F2 avec aperçu, Alt+Entrée, Maj+Alt+F
- [ ] TypeScript / TSX (vtsls) dans `ui/` : mêmes fonctions ; ESLint et Tailwind dans un `.tsx` ; Prettier au formatage
- [ ] HTML, CSS, JSON, TOML : diagnostics, complétion ; survol et complétion de `package.json`, `tsconfig.json`, `Cargo.toml` par les schémas livrés, sans réseau
- [ ] Panneaux Problèmes (pastilles) et Sortie (journal par serveur), compteurs dans l'explorateur, état des serveurs dans la barre d'état, « Redémarrer » d'un serveur en échec
- [ ] Serveur absent (hors modules livrés) : commande d'installation montrée, exécutée dans un terminal visible après accord
- [ ] Cargo : build / check / clippy dans le panneau Cargo, diagnostics `cargo`, runnables ▶ (Exécuter, Tester, Déboguer)
- [ ] « Vérifier avec Clippy » appliqué dès le démarrage de rust-analyzer (avant la Task 11 : seulement après un changement du réglage)
- [ ] Réglages › Modules : versions livrées, « Mettre à jour », « Revenir à la version livrée »
- [ ] Premier lancement sur le Mac : serveurs livrés lancés depuis le `.app` (bit exécutable, quarantaine), Node livré, Tailwind (son `.node` non signé ?)
- [ ] Barre d'état : infobulle de la mémoire détaillée (« IDE · Interface · rust-analyzer · vtsls · Terminaux… »)
- [ ] Mémoire IDE + serveurs sur ce dépôt (rust-analyzer + vtsls + Tailwind) < 2,5 Go
- [ ] Mesures Mac 8 Go sur macOS

## Phase 3

- [ ] PowerShell sans PSReadLine (lecteur d'écran) ou Entrée liée par l'utilisateur à un script : l'état reste « invite » (pas de suggestions), jamais « saisie » pendant une commande
- [ ] PowerShell : le profil de l'utilisateur est chargé (son invite, ses alias) ; une invite oh-my-posh / starship garde son indicateur d'erreur et n'est pas marquée deux fois ; une touche Entrée liée par l'utilisateur à un script garde son action
- [ ] Chemin avec espaces et accents (dossier du projet, `<données>`)
- [ ] « Intégration du shell » désactivée → nouveau terminal lancé comme en Phase 1 (le shell seul, sans argument)
- [ ] pwsh 7 (« Réglages › Terminal › Shell › PowerShell 7 ») : mêmes vérifications que PowerShell 5.1
- [ ] fish : `config.fish` lu, son `fish_prompt` gardé (avec le statut de la dernière commande), états autour d'une commande
- [ ] `pnpm -C ui ` → scripts de `ui/package.json` en tête ; `cargo t` → `test` ; `cargo test -p ` → membres ; `git checkout ` → branches puis fichiers ; `cd "docs/` → dossiers
- [ ] Tab / Entrée acceptent, ↑ ↓ choisissent, Échap ferme sans être envoyé au shell ; menu fermé : Tab, Entrée, ↑ ↓, Échap vont au shell
- [ ] `vim` (Git Bash), `Read-Host` (PowerShell) : aucun menu, aucune touche interceptée (Ctrl+Espace, Tab, Échap vont au programme)
- [ ] Menu du terminal : « Suggestions » (case = réglage), « Afficher les suggestions » `Ctrl+Espace` ; clic sur une ligne du menu
- [ ] Thème clair et sombre
- [ ] **pwsh 7** : « Réglages › Terminal › Shell › PowerShell 7 », nouveau terminal ; `git checkout `, `pnpm -C ui ` → menu de suggestions comme sous PowerShell 5.1 ; `Read-Host` → aucun menu ; son profil (`$PROFILE`) chargé
- [ ] **Glisser un panneau latéral** (Explorateur, Git, Historique, Rechercher, Dépendances, Exécution) par son titre : vers un autre groupe, en partage d'écran, parmi les éditeurs (il devient un onglet), vers la 2ᵉ fenêtre, lâché sur le bureau (nouvelle fenêtre) ; la barre d'activité l'affiche / le masque où qu'il soit ; disposition retrouvée après redémarrage
- [ ] **Barre de titre** : déplacer la fenêtre en la saisissant au-dessus des îlots, entre eux, autour du champ de la palette et aux deux extrémités ; un îlot ou un bouton ne déplace jamais la fenêtre ; même chose dans la fenêtre d'accueil
- [ ] **Double-clic** sur une zone libre de la barre de titre → agrandit ; second double-clic → restaure (Mac : même comportement que le double-clic d'une barre de titre native, réglage « Double-cliquer sur la barre de titre » du système)
- [ ] **`gh` sur le vrai dépôt** (branche de test poussée) : carte « Pull request » de l'historique → numéro, état, vérifications ; « Créer une pull request » → confirmation montrant la commande `gh pr create …`, la PR apparaît sur GitHub (la fermer ensuite) ; « Ouvrir dans le navigateur » ; `gh` déconnecté (`gh auth logout`) → la carte propose « Se connecter » (`gh auth login` tapé dans un terminal)
- [ ] **Confiance, dépôt fraîchement cloné** (`git clone` d'un dépôt avec `build.rs` ou des scripts `postinstall`, hors des dossiers de confiance) : bandeau « Ce projet peut exécuter du code… », badge « Mode restreint » ; rust-analyzer non démarré, panneau Git « Git est désactivé en mode restreint », ▶ grisé avec l'infobulle « Faire confiance au projet pour exécuter » ; « Faire confiance » → bandeau et badge disparaissent, rust-analyzer et Git démarrent **sans recharger la fenêtre** ; « Faire confiance au dossier parent » absent pour un dossier directement sous `C:\`, le dossier de l'utilisateur ou Téléchargements
- [ ] **« Rester en mode restreint »** : le bandeau se ferme dans cette fenêtre, le badge reste, rien ne démarre ; une 2ᵉ fenêtre du même projet ou une réouverture du projet remontre le bandeau ; clic sur le badge → même choix
- [ ] **Captures maquettes** : comparer à la souris l'écran Git et la palette avec `docs/design/jet-01/screens/Git.png` et `Palette.png` (clair et sombre) ; écarts relevés par l’assistant dans la section suivante

## Phase 4

- [ ] Réglages › Agents : l'état affiché est juste ; « Installer » montre la ligne exacte, demande confirmation, la tape
- [ ] « Se connecter » ouvre la connexion de l'agent ; l'état passe à « Installé ».
- [ ] Nouvelle session (disposition Agents) : un tour avec un outil, une demande de permission (carte), « Autoriser
- [ ] Une proposition de l'agent : « Voir le diff » ouvre la relecture ; accepter un bloc (le fichier ouvert change,
- [ ] « Arrêter » puis « Reprendre » : la conversation se recharge.
- [ ] Une trace enregistrée (`ABSINTHE_AGENT_TRACE`) ajoutée aux scénarios de `crates/agents/tests/scenarios/`.
- [ ] « Corriger avec l'agent » (Problèmes : une ligne, un fichier ; palette « corriger les erreurs du projet ») : le
- [ ] Réglages › MCP : ajouter un serveur avec une valeur `secret:` ; le fichier `mcp.toml` ne contient que la
- [ ] `.absinthe/mcp.toml` d'un dépôt : ses serveurs ne sont **pas** donnés tant que les fichiers de configuration des
- [ ] Trois sessions sur deux projets, deux fenêtres : le tableau de bord les liste toutes ; filtres « En attente »
- [ ] Disposition « Agents » / « Code » depuis la barre de titre, avec une fenêtre étroite (1186 px) et large (1440 px).
- [ ] Trousseau (secrets MCP, clés d'API des agents), `brew install --cask claude-code`, installateurs des agents.
- [ ] Mémoire avec 1 puis 3 sessions sur macOS
- [ ] « Taille de l'interface » (×0,5 à ×2) : zoom du webview correct, y compris les menus.
- [ ] Comparer à `docs/design/jet-01/screens/Agents.png` (sombre et clair) à 1440 × 900.

## Phase 5

- [ ] Docker Desktop (Windows), OrbStack et Colima (Mac) : le panneau (`Ctrl+Maj+O`) détecte le moteur, liste les
- [ ] Manquants du plan (Task 2) : entrées dynamiques de la palette, suppression d'images / volumes / réseaux, ports et
- [ ] Raccourci : `Ctrl+Maj+O` (au lieu de `Ctrl+Maj+U`, en conflit sur macOS).
- [ ] PostgreSQL, MySQL, MariaDB, Redis réels (pas seulement les conteneurs de test) : connexion, structure, requêtes,
- [ ] Le panneau « Bases de données » et la boîte « Créer une base de test » n'ont pas de maquette précise
- [ ] Captures 1440×900 clair et sombre comparées à `Data.png` (je n'ai comparé qu'à 1280×720, sombre).
- [ ] « Créer une base de test » : image téléchargée, port libre, mot de passe au trousseau, base supprimée à la
- [ ] Environnements : la liste ne se remplit que par `env_save` (aucun éditeur dans l'interface : le sélecteur de la
- [ ] Écarts de conception assumés (Tasks 5 et 6) : structure d'une table dans l'explorateur (pas de panneau
- [ ] **L'interface distante n'a pas été pilotée** (l'instance de vérification n'a pas pu démarrer avec un profil
- [ ] Agent SSH : Pageant, agent OpenSSH de Windows, `SSH_AUTH_SOCK` (code écrit, non essayé contre un vrai agent).
- [ ] Docker distant contre un vrai démon (socket standard seulement, API figée en 1.44). Compose et « terminal dans
- [ ] Serveur de langage réel sur un hôte (testé avec un faux serveur seulement).
- [ ] Agents d'IA : refusés sur un projet distant, avec explication (worktree distant et traduction des chemins ACP
- [ ] Bases par tunnel : TLS `verify-full` refusé à travers un tunnel (pas de rétrogradation silencieuse) ; le tunnel
- [ ] Hors ligne : les documents ouverts restent à l'écran mais l'enregistrement échoue tant que le lien est coupé.
- [ ] Lien Wi-Fi réellement coupé, Trousseau macOS, tunnel vers une vraie base en lecture seule.
- [ ] Mesures de la Task 13 pour le distant (latence, écho du terminal, reconnexion, mémoire par connexion) non prises.
- [ ] Comparer à `Welcome.png` / `Welcome.light.png` à 1440×900 (clair et sombre).
- [ ] Absents volontairement : « Nouveau projet depuis un modèle » (décision de l'auteur en attente), « Se connecter en
- [ ] « Réglages » est une entrée de la colonne de gauche (la maquette n'en a pas) : à valider.
- [ ] Markdown : les blocs de code sont colorés comme dans l'éditeur (Rust, TS/JS/JSX/TSX, JSON, CSS, HTML, YAML,
- [ ] « Ouvrir dans la même fenêtre fait crash » : **non reproduit** (ouvrir un projet dans la fenêtre d'un autre,
- [ ] Interface agent compressée : la colonne « Plan » n'apparaît plus qu'à partir de 800 px (au lieu de 560) et les

## Phase 6

- [ ] Réglages › Plugins : les quatre exemples de `examples/plugins/`, onglet « Parcourir et mettre à jour ».
- [ ] `F1` (guide), Réglages › Exporter et importer (cases à cocher), Sortie › Absinthe.
- [ ] Installateur à la main : page « Options » (case clic droit), case « raccourci bureau » décochée à la fin.
- [ ] Explorateur : « Ouvrir avec Absinthe » (sous Windows 11 : « Afficher plus d'options »).
- [ ] `node scripts/test/plugin-panel-isolation.mjs` après toute montée de version de Tauri ou de WebView2.
- [ ] Journaux, paquet de diagnostic, bandeau après plantage, export de la console SQL.
- [ ] Sauvegarder la clé de l'updater (gestionnaire de mots de passe + copie hors ligne).
- [ ] La publication GitHub `updates` n'existe pas encore (`docs/release.md`).
- [ ] macOS : DMG, « Ouvrir avec », panneaux de plugins, mise à jour, mesures — rien n'a été essayé.
