# Panneaux d'extension : mises à jour partielles et dessin borné — conception

Statut : validée par l'auteur (2026-12-24). Approche B choisie par l'auteur ; les points marqués « choix » sont de Claude.

## Pourquoi
L'auteur : « le facteur limitant, c'est le redessin à chaque fois ». Ensuite viendra un toolkit très complet de
composants (conception à part), qui doit partir d'un moteur qui ne redessine pas tout.

Aujourd'hui (lu dans le code, pas encore mesuré) : l'extension envoie toute la vue en JSON à chaque changement,
l'application la relit et la vérifie en entier, et le panneau reconstruit tous ses éléments, lignes hors écran
comprises. Les éléments sont repérés par leur rang : en insérer un décale l'état de tous les suivants.

## Objectifs
- Une extension n'envoie que ce qui change ; la bibliothèque Rust calcule la différence toute seule.
- Le dessin d'une liste, d'une table, d'un arbre ou d'un journal ne coûte que les lignes visibles.
- Une console : ajouter des lignes sans renvoyer les précédentes.
- Les vues complètes et les extensions 1.0 à 1.2 marchent sans changement.

## Non-objectifs
- Le toolkit de composants (chantier suivant), hormis le journal ci-dessous.
- Dessin natif ou page web par l'extension (ADR 0012, 0013). Changement du WIT.
- Découper le panneau en plusieurs entités GPUI : seulement si la mesure le demande.

## Anti-objectifs
- Un panneau qui affiche un état faux parce qu'une mise à jour a été appliquée sur la mauvaise base.
- Un texte tapé par l'utilisateur écrasé par une valeur ancienne de la vue gardée.
- Une limite de la vue contournée par une suite de petites mises à jour.

## Approches
- **A. Optimiser l'application seule** (virtualisation, identités stables, cache). Les extensions ne changent pas, mais
  envoient toujours tout.
- **B. Mises à jour partielles, plus A — retenue.** Plus de travail ; une extension dans un autre langage que Rust doit
  produire les opérations elle-même pour en profiter.
- **C. Dessin natif par l'extension.** Écarté par l'ADR 0013.

## Conception

### 1. Messages
La réponse de `on-panel-message` et `post-to-panel` portent la même chaîne qu'aujourd'hui, soit une vue complète
(`items`, plus un `rev` facultatif), soit une mise à jour :

```json
{ "base": 7, "rev": 8, "patch": [
  { "op": "replace", "at": [0, 2], "node": { "type": "text", "text": "Prêt" } },
  { "op": "insert",  "at": [1, 0], "node": { "type": "separator" } },
  { "op": "remove",  "at": [3] },
  { "op": "append",  "id": "console", "lines": ["…"] }
] }
```
- `at` : les rangs depuis la racine, à travers `div`, `row`, `column` et `split`. Les opérations s'appliquent dans l'ordre.
- `append` vise un élément par son `id` : `lines` pour un journal, `rows` pour une table, `items` pour une liste.
- L'application applique la mise à jour sur la vue qu'elle garde, seulement si `base` est son `rev` actuel. Sinon, ou si
  une opération est invalide, elle ne change rien et envoie l'événement `open` : l'extension répond par une vue complète.
  Pour ne pas boucler : un seul `open` à la fois ; les mises à jour qui arrivent entre-temps et ne conviennent pas sont
  ignorées, et l'erreur n'est affichée que si la réponse à `open` ne convient pas elle-même.
- Tout ou rien : le résultat passe les mêmes vérifications qu'une vue complète (limites comprises) avant de remplacer
  l'ancienne.
- Les états (`value`, `checked`, `selected`) ne sont repris que des éléments **apportés** par le message.
- Les mises à jour sont permises à partir de `api = "^1.3"`.

### 2. Bibliothèque Rust (`absinthe-plugin-ui`)
Un objet `Panel` garde la dernière vue envoyée. L'auteur construit toute sa vue comme aujourd'hui et appelle :
- `panel.answer(view, &event) -> String` : vue complète à `open` (ou la première fois), sinon la différence ;
- `panel.update(view) -> String` : la différence, pour `post-to-panel` ;
- `panel.append(id, lignes) -> String` : sans reconstruire la vue (la copie gardée suit).
La différence compare les éléments rang par rang (choix) : un élément inséré au milieu d'une longue colonne fait
remplacer les suivants. `append` couvre le cas fréquent.
Deux fenêtres qui affichent le même panneau se resynchronisent par `open` : au pire, le coût d'aujourd'hui.

### 3. Journal (nouvel élément)
`{ "type": "log", "id": "console", "lines": ["…"], "follow": true }` : texte à chasse fixe, virtualisé, qui suit la fin
tant que l'utilisateur n'a pas remonté. Garde les 10 000 dernières lignes (choix) ; au-delà les premières tombent.

### 4. Dessin
- `list`, `table`, `tree`, `log` : virtualisés (`uniform_list`, lignes de même hauteur, comme la grille SQL).
- Choix : jusqu'à 200 lignes, l'aspect actuel (hauteur du contenu). Au-delà, l'élément a son propre défilement, 400 px,
  ou la place restante avec `fill: true`. `log` défile toujours.
- L'identité GPUI d'un élément vient de son `id`, sinon de son chemin, plus d'un compteur.

### 5. Limites
Choix : 50 000 éléments au lieu de 5 000 **pour les listes, tables et arbres de plus de 200 lignes** ; ce qui est
dessiné en entier reste limité à 5 000 (une ligne de table compte 1 + une cellule par colonne), le journal compté à part ;
4 Mio par message et pour le texte gardé des journaux ; `post-to-panel` reste à 1 Mio.

### 6. Mesure et réussite
Avant tout changement : un test qui chronomètre lecture, vérification et dessin sur une table de 10 000 cellules et une
console, rejoué après. Visé (choix) : changer un texte dans un panneau portant une table de 10 000 cellules prend moins de 16 ms côté
application ; une console à 1 000 lignes par seconde reste fluide ; défiler ne reconstruit que le visible.

### 7. Livraison
1. Mesure.
2. Virtualisation et identités stables (profite à toutes les extensions, sans changement chez elles).
3. Mises à jour partielles, `Panel`, journal, API 1.3.
4. Guide (anglais) et `ui-gallery`.

## Laissé au constructeur
Forme des types Rust, réglage exact des hauteurs de ligne, textes d'erreur (en et fr).
