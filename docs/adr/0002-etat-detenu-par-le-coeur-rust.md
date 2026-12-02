# 0002 — L'état appartient au cœur Rust, les fenêtres ne font qu'afficher

- **Statut :** accepté (auteur), validé par le prototype sur Windows.
- **Contexte :** multi-écrans « fondamental » (cahier §3.3), sessions indépendantes des fenêtres (§5).
- **Options :** A — le cœur Rust détient fenêtres, panneaux et ressources ; B — la fenêtre principale détient l'état ; C — base Code-OSS.
- **Décision :** A.
- **Conséquences / preuves (prototype) :** un registre `panneau → fenêtre` (tests unitaires) ; dockview ne gère que la géométrie interne d'une fenêtre. Vérifié : un terminal qui exécute `ping -t` change de fenêtre sans interruption (historique réaffiché depuis un tampon de 1 Mio) ; fermer une fenêtre renvoie ses panneaux dans la dernière fenêtre active ; une fenêtre vidée se ferme ; un rechargement de page reconstruit la fenêtre depuis le cœur. Pièges relevés : créer une fenêtre depuis une commande Tauri synchrone bloque sous Windows (commande `async` obligatoire) ; les commandes synchrones tournent sur le thread principal.
