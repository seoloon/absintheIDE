# Phase 4 — mesures macOS (à remplir par l'auteur)

Référence Windows : `docs/perf/phase4-windows.md`. Les budgets viennent de la conception de la phase 4 (§11).

**Machine :** Mac ___ (puce ___), 8 Go, macOS ___.

| Mesure | Méthode | Résultat | Budget | OK |
|---|---|---|---|---|
| Mémoire de l'IDE, 1 session Claude Code au repos | infobulle de la barre d'état, 1 min après le démarrage de la session | | — (noter) | |
| Mémoire de l'IDE, 3 sessions (2 projets), au repos | idem | | < 2,5 Go avec les serveurs de langage | |
| Création d'une session (dépôt de cet IDE) | du clic sur « Nouvelle session » à l'état « prête » | | < 2 s | |
| Liste des fichiers à relire, après un tour qui écrit 200 fichiers | ouvrir la relecture (« Voir le diff ») | | < 1 s | |
| Défilement d'une longue conversation | un tour long (plusieurs milliers de lignes de sortie) | | fluide, 60 i/s | |
| Trousseau : secret MCP, clé d'API | créer, relire, supprimer | | fonctionne sans invite | |
| « Taille de l'interface » ×0,5 à ×2 | chaque valeur, menus compris | | zoom net, rien de coupé | |

## Remarques
