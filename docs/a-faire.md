# À faire et à vérifier

## À porter

Ce que l'ancienne interface (avant le 2026-12-12, commit `05bc51a` et ses parents) faisait et que celle-ci ne fait pas encore.
Le cœur sait déjà le faire quand c'est indiqué.

- [ ] Éditeur : indexer ou rejeter un bloc depuis la gouttière (possible dans le diff).
- [ ] Éditeur : plusieurs curseurs, déplacer ou copier une ligne, prochaine occurrence.
- [ ] Éditeur : ▶ exécuter, tester, déboguer à côté d'une fonction Rust.
- [ ] Éditeur : ampoule des corrections, actions rapides dans les manifestes.
- [ ] Éditeur : le même fichier dans deux groupes (diviser déplace l'onglet).
- [ ] Vue unifiée du diff modifiable.
- [ ] Barre d'état : les tâches en cours (« ● tauri dev · :1420 »), un clic ouvre l'adresse trouvée, menu Ouvrir, Afficher le
  terminal, Arrêter (cœur : `find_local_url`, déjà appelé par `tasks.rs`).
- [ ] Diff : replier les lignes inchangées (« N lignes inchangées »).
- [ ] Diff d'une proposition d'agent : « Tout accepter », « Tout rejeter » (la carte de la conversation le fait).
- [ ] Palette, `@` : les symboles du fichier ouvert quand le serveur n'en donne aucun pour le projet.
- [ ] Glisser un onglet vers une autre fenêtre ou sur le bureau (le menu de l'onglet le fait).
- [ ] Détection du projet : configurations en double signalées ; menus du clic droit du détail (copier, ouvrir le manifeste).
- [ ] Proposer d'installer un serveur de langage absent.
- [ ] Plugins : extraits (snippets) et modes de coloration (`highlight`), lus mais sans effet.
- [ ] Environnements d'un projet (cœur : `environments.rs`, sans interface).
- [ ] Après une mise à jour : signaler un module facultatif plus ancien que celui du manifeste.
- [ ] Conteneurs de bases de test laissés par un plantage : à supprimer au démarrage suivant.
- [ ] Taille de l'interface sur macOS.
- [ ] Canal LSP par fenêtre du cœur (`crates/lsp/src/channel.rs`) : plus utilisé par l'application, à retirer.

Les limites plus petites sont notées dans le code : `grep -rn "shortcut:" crates/app/src`.

## À vérifier à la main

Ce qu'aucun test ne couvre (souris, macOS, comptes et serveurs réels).

### macOS (rien n'a été essayé sur un vrai Mac)

- [ ] `pnpm release:build` : les deux architectures, `.dmg`, signature de la mise à jour.
- [ ] Premier lancement : Gatekeeper, serveurs livrés lancés depuis le `.app`, `PATH` du shell de connexion.
- [ ] Barre de menus, raccourcis sur Cmd, « Ouvrir avec », clic sur le Dock, feux dans leur îlot.
- [ ] Mise à jour d'une version à la suivante, dans `/Applications` et avec mot de passe.
- [ ] Trousseau (mots de passe, secrets MCP), codelldb, aperçu Slint.
- [ ] Budgets de l'ADR 0006 sur le Mac 8 Go.

### Installation et mise à jour

- [ ] Installer par-dessus une version 0.1.0-beta.3 : réglages, projets récents, mots de passe et sessions retrouvés.
- [ ] Mise à jour depuis 0.1.0-beta.3 par le canal, de bout en bout.
- [ ] Installateur à la main : page « Options » (clic droit « Ouvrir avec Absinthe »), raccourci du bureau.
- [ ] Sauvegarde de la clé de l'updater (gestionnaire de mots de passe et copie hors ligne).

### Fenêtres et souris

- [ ] Glisser un onglet dans la fenêtre : regrouper, diviser, redimensionner ; disposition retrouvée à la réouverture.
- [ ] Deux écrans d'échelles différentes ; fenêtre posée sur un écran débranché ensuite.
- [ ] Taille minimale (720 × 480) de chaque fenêtre, thèmes clair et sombre, ×0,5 à ×2.
- [ ] Même fichier dans deux fenêtres, frappes alternées : textes identiques.
- [ ] Ctrl+Z après « Garder la nôtre / la leur / les deux » et après « Accepter le bloc » (le pilote de test n'envoie pas Ctrl).

### Comptes et serveurs réels

- [ ] `gh` sur le vrai dépôt : pull request affichée, créée.
- [ ] Une session de chaque agent : connexion, permission, proposition acceptée, arrêt puis reprise.
- [ ] Docker Desktop, OrbStack, Colima ; bases réelles en lecture seule ; base de test créée et supprimée.
- [ ] Hôte SSH réel : clé avec phrase secrète, agent SSH, Pageant, serveur de langage distant, coupure du Wi-Fi.
- [ ] Projet Slint de l'auteur ; projet avec `build.rs` fraîchement cloné, en mode restreint.
- [ ] Terminal : pwsh 7, oh-my-posh ou starship, fish, vim, ConPTY avec 50 Mo de sortie.
