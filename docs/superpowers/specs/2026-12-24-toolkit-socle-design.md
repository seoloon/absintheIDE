# Toolkit de composants, lot 1 : le socle — conception

## Pourquoi

Les extensions doivent pouvoir construire « tout type d'interface, comme dans VS Code ». Les panneaux ont 27
éléments, mais rien qui flotte, se replie ou mélange les styles dans une phrase, et les listes longues
n'acceptent que du texte. Ce lot ajoute ces briques ; les lots suivants s'appuient dessus.

## Le chantier entier

1. **Socle** (ce document) : popovers, menus, dialogues, repli, survol et focus, texte riche, liste virtualisée à
   contenu libre.
2. Saisie : nombre, mot de passe, date, couleur, combobox, messages de validation.
3. Composants assemblés dans le SDK : accordéon, fil d'Ariane, pagination, étapes, formulaire, carte, alerte,
   barre d'outils…
4. Graphiques.
5. Éditeur de code et comparaison de fichiers.

Les autres emplacements (éditeurs personnalisés, décorations) viendront ensuite.

## Approches

- **A. Catalogue natif** : chaque composant ajouté à l'application. Homogène et rapide, mais une extension reste
  limitée à la liste.
- **B. Briques fortes, composants assemblés dans le SDK** (retenue) : l'application ne fournit que ce qu'une
  extension ne peut pas faire seule ; le reste s'écrit en Rust dans `absinthe-plugin-ui`, et un auteur peut
  inventer ses composants. Une interaction propre à un composant assemblé fait un aller-retour par l'extension.
- **C. Webviews** : sans limite, mais revient sur la décision du 10 décembre (ADR 0013).

## Objectifs

- Les six briques ci-dessous, à l'allure d'Absinthe.
- **Ce qui n'est que de l'affichage reste dans l'application** : ouvrir, fermer, replier se font sans
  aller-retour. L'extension n'est prévenue que si elle le demande.
- La galerie d'exemple montre chaque brique.
- API **1.4** ; les extensions existantes ne changent pas.

## Non-objectifs

Saisie avancée, composants assemblés, graphiques, code (lots 2 à 5) ; lignes de hauteurs différentes ;
événements de défilement et de redimensionnement ; infobulle à contenu libre ; dialogue ouvert hors d'un panneau
(`ask` et `prompt` existent).

## Anti-objectifs

- Un widget brut de la bibliothèque, sans l'habillage de l'application.
- Une extension qui ouvre des dialogues sans que l'utilisateur ait rien fait, ou qui se fait passer pour
  l'application.
- Une brique qui contourne les limites de taille et de dessin.

## Conception

### États ouverts ou fermés

`open` suit la règle des autres composants : absent, l'application garde l'état ; donné, il le remplace.
`change: true` envoie un événement `change` (`item` : `"true"` ou `"false"`) quand l'utilisateur l'ouvre ou le
ferme. L'état d'un repli est conservé sur le disque avec les autres valeurs ; celui d'un popover ou d'un dialogue
ne l'est pas.

### Popover

`popover { id, trigger, items, open?, change }`. `trigger` est un `button` : son clic ouvre ou ferme, sans
envoyer `click`. Le contenu flotte près du bouton, sur la surface des menus ; Échap ou un clic dehors le ferme.

### Menu

`menu { id, trigger, entries }`, avec `entries` : `{ id, label, icon?, danger, disabled, checked?, entries }`
(sous-menus) ou un séparateur. C'est le moteur de menus de l'application (clavier compris). Un choix envoie
`menu` avec `id` (le menu) et `item` (l'entrée). Le menu contextuel existant ne change pas.

### Dialogue

`dialog { id, title, items, trigger?, open?, change }`, affiché avec la modale de l'application.

- Son en-tête porte toujours **le nom de l'extension**, que celle-ci ne peut ni changer ni masquer.
- L'utilisateur peut toujours le fermer (×, Échap, fond).
- `open: true` venant de l'extension n'agit que **dans la réponse à un geste de l'utilisateur**. Depuis une
  minuterie ou `post-to-panel`, il n'ouvre rien (`open: false` ferme toujours). La même règle vaut pour
  `popover`. Seuls les éléments apportés par la réponse agissent : un `open: true` resté dans la vue depuis une
  réponse précédente ne rouvre pas ce que l'utilisateur a fermé.
- Un seul à la fois par fenêtre. Il se ferme si le panneau est fermé ou caché, ou l'extension désactivée.

Un popover ou un dialogue ne contient ni popover ni dialogue (menus et listes déroulantes permis).

### Repli

`collapsible { id, title, items, open?, change }`. Un en-tête avec chevron, comme dans les arbres ; fermé par
défaut. Le contenu replié n'est pas dessiné.

### Survol et focus

Sur `div` avec un `id` :
- `on_hover` : événement `hover`, `item` : `enter` ou `leave`.
- `on_focus` : la boîte devient focusable ; événements `focus` et `blur`.

Des survols en attente se remplacent : seul le dernier état part. Le style `hover` existant reste la façon
normale de réagir au survol sans aller-retour.

### Texte riche

`rich { id?, spans }`, avec `spans` : `{ text, color?, bg?, bold, italic, underline, strikethrough, mono,
click?, link? }`. Un paragraphe qui passe à la ligne. `click: "x"` envoie `click` avec `id` (le `rich`) et
`item: "x"`. `link` suit la règle des liens Markdown : web seulement, et l'adresse est montrée avant l'ouverture.

### Liste virtualisée libre

`virtual { id, row_height, rows, fill }` : chaque ligne est un élément, toutes de la même hauteur (16 à 400 px),
et seules les lignes visibles sont construites. Hauteur : 400 px, ou le reste avec `fill` (2 000 px au plus),
comme les listes longues.

- Une ligne contient : `div`, `row`, `column`, `text`, `heading`, `rich`, `badge`, `icon`, `button`,
  `checkbox`, `switch`, `progress`, `menu`, `spacer`, `separator`. Rien qui demande un état propre à la ligne
  (saisie, image, canevas, liste dans la liste).
- Les boutons d'une ligne ont un `id` distinct par ligne, choisi par l'extension.
- Mises à jour partielles : `append` ajoute des lignes (champ `nodes`) ; `replace`, `insert` et `remove`
  atteignent une ligne par son rang.

### Limites

- Tout élément compte, dans les popovers, dialogues et replis compris, fermés ou non (5 000 dessinés).
- `virtual` : tous les éléments comptent dans les 50 000 ; dans les 5 000 dessinés, 50 lignes à la taille de la
  plus grosse.
- La profondeur (16) vaut pour le contenu flottant et les lignes.
- Menu : 100 entrées, sous-menus compris. `rich` : 1 000 fragments, chacun compté comme un élément.

Une extension qui dépasse voit sa vue refusée, avec la raison dans son journal, comme aujourd'hui.

### SDK

```rust
popover("more", button("more-b", "").icon("dots"), [button("rename", "Renommer").ghost()])
menu("file", button("file-b", "Fichier"), [entry("new", "Nouveau"), separator_entry()])
dialog("confirm", "Supprimer ?", [row([spacer(), button("yes", "Supprimer").danger()])])
collapsible("net", "Réseau", [input("host"), input("port")])
rich([span("3 erreurs").color("danger").click("errors"), span(" dans "), span("main.rs").mono()])
virtual_list("hits", 28., results.iter().map(row_of)).fill()
```

`Panel` calcule les différences à travers ces nouveaux conteneurs.

### Vérification

- Tests : limites à travers chaque conteneur, états donnés ou gardés, `open` ignoré hors d'un geste, mises à jour
  partielles dans une liste virtuelle, contenu d'une ligne refusé.
- Dans l'application : nouvel onglet de la galerie, au clavier et à la souris, thèmes sombre et clair, à côté des
  maquettes `docs/design`.
- Mesure : une liste de 10 000 lignes libres reste sous 16 ms par image.
- Guide (`docs/book`) à jour ; textes de l'interface en anglais et en français.

## Laissé au constructeur

Les widgets de la bibliothèque à habiller ou les composants de l'application à réutiliser, les noms internes, et
le découpage du code. Un point à tenir : **une seule** fonction dit ce qu'un élément contient, et le contrôle des
limites, les états, les mises à jour et le dessin passent tous par elle.
