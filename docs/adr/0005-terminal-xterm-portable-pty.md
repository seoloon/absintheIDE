# 0005 — Terminal : xterm.js + portable-pty

- **Statut :** accepté (prototype Windows).
- **Décision :** `@xterm/xterm` 6 + `@xterm/addon-fit` côté vue ; `portable-pty` (ConPTY sous Windows) côté cœur. Un thread lecteur par terminal remplit un historique borné (1 Mio) et l'envoie à la fenêtre affichée via un `Channel` Tauri en **octets bruts** (`InvokeResponseBody::Raw` → `ArrayBuffer` ; un `Vec<u8>` serait sérialisé en tableau JSON de nombres). Sans fenêtre attachée, le lecteur continue : le shell ne se bloque jamais.
- **Mesures Windows :** 50 Mo affichés en 38 s, gel d'interface max 33 ms. Débit limité par ConPTY et un message IPC par lecture de 16 Ko : regrouper les envois si nécessaire.
- **Phase 1 :** couper l'historique sur une frontière de ligne (aujourd'hui la coupe peut tomber au milieu d'une séquence UTF-8/ANSI).
