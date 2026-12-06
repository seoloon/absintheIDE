# Phase 4 — liste de vérification de l'auteur (agents IA)

Ce que l'assistant ne peut pas faire seul (vrais comptes, installateurs, Mac). Cocher au fur et à mesure.

## Une session complète par agent, avec un vrai compte

Pour chacun : Claude Code, Codex, OpenCode, Gemini CLI.

- [ ] Réglages › Agents : l'état affiché est juste ; « Installer » montre la ligne exacte, demande confirmation, la tape
  dans un terminal visible ; la liste se relit ensuite (bouton « Relire »).
- [ ] « Se connecter » ouvre la connexion de l'agent ; l'état passe à « Installé ».
- [ ] Nouvelle session (disposition Agents) : un tour avec un outil, une demande de permission (carte), « Autoriser
  une fois » et « Toujours pour ce projet » (la règle apparaît dans les Règles).
- [ ] Une proposition de l'agent : « Voir le diff » ouvre la relecture ; accepter un bloc (le fichier ouvert change,
  `Ctrl+Z` le défait) ; rejeter un bloc ; modifier la région à la main puis accepter → conflit, choix explicite.
- [ ] « Arrêter » puis « Reprendre » : la conversation se recharge.
- [ ] Une trace enregistrée (`ABSINTHE_AGENT_TRACE`) ajoutée aux scénarios de `crates/agents/tests/scenarios/`.

## Points propres à l'IDE

- [ ] « Corriger avec l'agent » (Problèmes : une ligne, un fichier ; palette « corriger les erreurs du projet ») : le
  message envoyé est lisible dans la conversation (format `diagnosticText`).
- [ ] Réglages › MCP : ajouter un serveur avec une valeur `secret:` ; le fichier `mcp.toml` ne contient que la
  référence ; une session le reçoit. Importer depuis Claude Code / Codex : les commandes sont montrées avant l'import.
- [ ] `.absinthe/mcp.toml` d'un dépôt : ses serveurs ne sont **pas** donnés tant que les fichiers de configuration des
  agents du projet ne sont pas confirmés.
- [ ] Trois sessions sur deux projets, deux fenêtres : le tableau de bord les liste toutes ; filtres « En attente »
  et « Actives » ; la barre d'état compte les permissions en attente.
- [ ] Disposition « Agents » / « Code » depuis la barre de titre, avec une fenêtre étroite (1186 px) et large (1440 px).

## macOS (Mac 8 Go)

- [ ] Trousseau (secrets MCP, clés d'API des agents), `brew install --cask claude-code`, installateurs des agents.
- [ ] Mémoire avec 1 puis 3 sessions : `docs/perf/phase4-macos.md` (à remplir, gabarit dans la procédure Mac).
- [ ] « Taille de l'interface » (×0,5 à ×2) : zoom du webview correct, y compris les menus.

## Captures finales

- [ ] Comparer à `docs/design/jet-01/screens/Agents.png` (sombre et clair) à 1440 × 900.
