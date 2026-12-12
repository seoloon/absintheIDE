# 0005 — Terminal : xterm.js + portable-pty

- **Remplacé en partie par l'ADR 0012 (2026-12-12)** : `alacritty_terminal` et un rendu GPUI au lieu de xterm.js ; `portable-pty` reste.
- **Statut d'origine :** accepté (prototype Windows).
- **Décision :** `@xterm/xterm` 6 + `@xterm/addon-fit` côté vue ; `portable-pty` (ConPTY sous Windows) côté cœur. Un thread lecteur par terminal remplit un historique borné (1 Mio) et l'envoie à la fenêtre affichée via un `Channel` Tauri en **octets bruts** (`InvokeResponseBody::Raw` → `ArrayBuffer` ; un `Vec<u8>` serait sérialisé en tableau JSON de nombres). Sans fenêtre attachée, le lecteur continue : le shell ne se bloque jamais.
- **Mesures Windows :** fichier de 52,4 Mo → 53,1 Mo reçus du PTY (CRLF + séquences ConPTY), dernière ligne affichée, en 38–40 s, gel d'interface max 33 ms. Débit limité par ConPTY et un message IPC par lecture de 16 Ko : regrouper les envois si nécessaire.
- **Phase 1 — régulation du flux obligatoire :** aujourd'hui rien ne ralentit le PTY quand l'affichage est en retard ; xterm rejette au-delà de ~50 Mo en attente (le prototype attrape l'exception pour ne pas bloquer le canal, les données sont perdues). Accusés de réception xterm → pause de la lecture du PTY.
- **Phase 1 — ordre des frappes :** chaque `invoke` est une tâche indépendante ; les écritures vers le PTY sont donc sérialisées côté interface (`serialWriter`).
- **Phase 1 :** couper l'historique sur une frontière de ligne (aujourd'hui la coupe peut tomber au milieu d'une séquence UTF-8/ANSI).
