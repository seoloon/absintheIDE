# Phase 3 — liste de vérification

Colonne **Windows (assistant)** : vérifié par l'assistant (tests du cœur, ou app isolée pilotée par CDP, sans souris), avec la référence de la vérification. Colonnes **souris** et **Mac** : à remplir par l'auteur (OK / KO + remarque).

## Intégration du shell (Task 11)

États lisibles dans les événements `terminalShell` du cœur (puis par les suggestions du terminal, Task 12). Aucun fichier de l'utilisateur n'est écrit : les scripts sont dans `<données>/shell/`.

| Vérification | Windows (assistant) | Windows souris | Mac |
|---|---|---|---|
| PowerShell 5.1, stratégie `Restricted` : `Get-ExecutionPolicy` répond `Restricted`, états invite → saisie → exécution → invite, la commande dans l'historique du projet | OK (test `powershell_integration_under_restricted_policy`, app isolée) | | — |
| PowerShell sans PSReadLine (lecteur d'écran) ou Entrée liée par l'utilisateur à un script : l'état reste « invite » (pas de suggestions), jamais « saisie » pendant une commande | OK sans PSReadLine (test `powershell_without_enter_hook_never_reports_input`) ; Entrée par script non vérifiable ici | | |
| PowerShell : le profil de l'utilisateur est chargé (son invite, ses alias) ; une invite oh-my-posh / starship garde son indicateur d'erreur et n'est pas marquée deux fois ; une touche Entrée liée par l'utilisateur à un script garde son action | invite enveloppée vérifiée ; pas de profil sur cette machine, ni oh-my-posh | | |
| Git Bash : `~/.bashrc` lu, états autour d'une commande, `vim` → exécution, `:q` → saisie ; dossier courant en chemin Windows | OK (test `git_bash_integration_and_vim`, app isolée) | | — |
| Chemin avec espaces et accents (dossier du projet, `<données>`) | OK (tests du cœur) | | |
| « Intégration du shell » désactivée → nouveau terminal lancé comme en Phase 1 (le shell seul, sans argument) | OK (app isolée) | | |
| pwsh 7 (« Réglages › Terminal › Shell › PowerShell 7 ») : mêmes vérifications que PowerShell 5.1 | absent de cette machine (arguments couverts par `powershell_args_use_encoded_command`) | | |
| zsh (macOS) : `echo $ZDOTDIR` donne la valeur de l'utilisateur (vide s'il n'en a pas), son `.zshenv` et son `.zshrc` sont lus (un alias à lui marche), `echo $HISTFILE` donne son fichier (`~/.zsh_history`), pas `<données>/shell/zsh/…`, et ↑ rappelle ses commandes d'avant, états autour d'une commande, `vim` → exécution, thème (powerlevel10k, starship) intact | — (absent ; `zsh_zdotdir_is_restored`) | — | |
| bash de macOS : `~/.bashrc` lu, états, `vim` → exécution | — | — | |
| fish : `config.fish` lu, son `fish_prompt` gardé (avec le statut de la dernière commande), états autour d'une commande | absent de cette machine (`fish_init_command_sources_script`) | | |

## Autocomplétion du terminal (Task 12)

Les « générateurs » des spécifications Fig ne sont jamais exécutés (test `script_generators_are_never_run`). Touches interceptées seulement menu ouvert ; `Ctrl+Espace` seulement quand le shell attend une saisie.

| Vérification | Windows (assistant) | Windows souris | Mac |
|---|---|---|---|
| `pnpm -C ui ` → scripts de `ui/package.json` en tête ; `cargo t` → `test` ; `cargo test -p ` → membres ; `git checkout ` → branches puis fichiers ; `cd "docs/` → dossiers | OK PowerShell 5.1 et Git Bash (app isolée, CDP) | | |
| Tab / Entrée acceptent, ↑ ↓ choisissent, Échap ferme sans être envoyé au shell ; menu fermé : Tab, Entrée, ↑ ↓, Échap vont au shell | OK PowerShell (PSReadLine : Échap efface la ligne seulement menu fermé) | | |
| `vim` (Git Bash), `Read-Host` (PowerShell) : aucun menu, aucune touche interceptée (Ctrl+Espace, Tab, Échap vont au programme) | OK | | |
| Menu du terminal : « Suggestions » (case = réglage), « Afficher les suggestions » `Ctrl+Espace` ; clic sur une ligne du menu | OK | | |
| Thème clair et sombre | OK (captures) | | |
| zsh (macOS) : `pnpm `, `git checkout `, `cd ~/` ; `vim` : aucun menu ; un thème (powerlevel10k, starship) n'est pas gêné | — (absent) | — | |
| bash de macOS, fish : mêmes vérifications | — (absent) | — | |
