# 0013 — Panneaux de plugins : composants et mise en page libre

Statut : accepté (2026-12-13)

## Contexte
Les panneaux de l'ADR 0012 n'avaient que huit éléments : un plugin ne pouvait pas faire un vrai outil. L'idée de
laisser un plugin écrire son interface en GPUI natif a été écartée : il faudrait charger des bibliothèques natives, sans
interface binaire stable en Rust (un plugin par version d'Absinthe et par système), sans bac à sable ni permissions, et
un plantage emporterait l'IDE.

## Décision
Le plugin reste en WebAssembly et **décrit** la vue ; l'IDE la dessine avec son GPUI. Un seul moteur, deux façons de
l'écrire, mêlées librement : des composants prêts, et des boîtes (`div`) stylées comme des éléments GPUI avec un canevas.

- Les éléments sont définis une fois, dans `crates/plugin-ui`, que l'IDE lit et avec lequel un plugin Rust écrit. La
  vue reste du JSON (le WIT ne change pas) : n'importe quel langage peut l'écrire.
- L'IDE garde l'état des composants par `id` ; la vue le remplace seulement quand elle le donne.
- Les événements partent un par un, dans l'ordre ; les frappes et les mouvements en attente sont fusionnés (pas de délai
  fixe).
- La vue reste une entrée non fiable : éléments et champs inconnus refusés, nombre, profondeur et taille bornés, images
  portées par le plugin (jamais chargées d'une adresse).
- Le plugin reçoit la langue, le thème, le nom du dossier du projet et une clé hachée, jamais son chemin.
- L'API des plugins passe à 1.1 ; une vue 1.0 reste valable.

## Conséquences
- Chaque action fait un aller-retour par le plugin, qui renvoie la vue entière : bien pour des outils, pas pour des jeux
  ou des animations fluides.
- Un élément nouveau est une évolution de l'API (`api = "^1.x"`) : une ancienne version de l'IDE le refuse.
- Pas encore fait : listes virtualisées, minuterie, raccourcis globaux du panneau, liaison pour d'autres langages que
  Rust.
