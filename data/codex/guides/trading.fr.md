module: rustcraft:villages
# Villageois et commerce

Chaque village a des villageois, et chacun est fermier, forgeron ou cartographe. Ils t’achètent ce que tu as en abondance contre des [[Coin|pièces]], et te vendent de la nourriture, des outils en fer, des armures, des torches, et le chemin vers le donjon le plus proche.

## Comment commercer

- Utilise un villageois (clic droit) pour ouvrir ses offres.
- Un échange prend ce qu’il coûte dans ton inventaire et te donne la marchandise. Il est refusé si tu ne peux pas payer.
- La fenêtre d’échange se ferme si tu t’éloignes de plus de **5 blocs**.
- Ton premier échange te vaut le succès [[page:achievements|Un prix honnête]].

### Les pièces

Les pièces sont la seule monnaie, et rien ne les fabrique. Gagne-en en vendant aux villageois, ou trouves-en : les coffres d’épave en contiennent 2 à 9 une fois sur deux, les coffres de trésor enterrés 8 à 24, et un trésor de pêche peut être de 4 pièces. Voir [[guide:structures|les structures]] et [[guide:fishing|la pêche]].

### Stock et réapprovisionnement

Chaque offre a un stock : combien de fois par jour un villageois la fait. Une fois épuisée, l’offre attend. Chaque villageois renouvelle toutes ses offres **au lever du soleil**. Le stock est compté par villageois, donc deux forgerons vendent deux fois plus d’épées.

## Les offres

### Niveaux

Un villageois gagne de l’expérience à chaque échange, davantage pour les offres de ses niveaux
élevés, et passe de **Novice** à Apprenti, Compagnon, Expert et **Maître**. Chaque niveau débloque
les offres de ce niveau : la fenêtre d’échange montre le niveau du villageois, son expérience et
les offres encore verrouillées.

{{table trading.offers | Tu donnes | Tu reçois | Par jour | Le chemin du donjon le plus proche}}

### Le chemin vers un donjon

La dernière offre du cartographe ne donne aucun objet : elle t’indique dans le tchat où se trouve le donjon le plus proche, de n’importe quel type (ruine, crypte ou sanctuaire), recherché dans un rayon de 2048 blocs. La réponse donne le type, la distance, l’un des huit points cardinaux, et, pour les cryptes et les sanctuaires, de combien de blocs il faut monter ou descendre. Par exemple : *« Le donjon le plus proche (crypte) est à 100 blocs vers le nord, 40 blocs plus bas »*.

Dans un monde sans donjons, la réponse est *« Aucun donjon n’est connu dans ce monde »*. Pour en savoir plus sur les donjons, voir [[guide:structures|les structures]].

## Les villageois

- De jour, un villageois se promène autour de chez lui et se repose entre deux promenades. **La nuit, il rentre chez lui et y reste.** Il passe les portes, et reste immobile pendant qu’il commerce.
- Rien ne peut blesser un villageois : les coups, les flèches et les potions jetables le laissent indemne. Les hostiles ignorent les villageois et ne chassent que les joueurs.

### Métiers

Chaque petite ou grande maison d’un village reçoit un villageois, né à l’intérieur. Les métiers se suivent dans l’ordre où les maisons sont bâties : fermier, forgeron, cartographe, puis de nouveau fermier. Un village de trois maisons ou plus a les trois. Les autres bâtiments, comme la forge, le grenier ou les champs, n’ont pas de villageois.

## Huit métiers, des villages qui grandissent

Les villageois ont huit métiers : fermier, forgeron, cartographe, pêcheur, berger, bibliothécaire,
guérisseur et maçon. Chacun a son poste de travail : le bac à compost, l’établi de forge, la table
des cartes, le fumoir à poisson, le métier à tisser, le pupitre de lecture, la table à remèdes et
la scie à pierre. Chaque maison d’un nouveau village est construite avec celui de son villageois.

Le jour, deux villageois proches ont un enfant quand un lit du village n’a pas de villageois qui
vit à côté, au plus une fois tous les deux jours chacun. L’enfant naît adulte, près du lit libre,
et prend le métier d’un poste de travail du village qui manque de villageois, sinon celui d’un
parent. Construis des lits et des postes de travail dans un village, et il grandit.

## Le tableau des commandes

Près du puits de chaque village se trouve un tableau des commandes. Utilise-le (clic droit) pour
lire les trois commandes qu’il affiche aujourd’hui, rendre celles que tu as remplies et voir ta
réputation. Prends une commande avec **/orders take <numéro>** près du tableau ; **/orders** liste les
tiennes et **/orders drop <numéro>** en abandonne une. Tu en tiens trois au plus.

- **Livrer** : apporte les marchandises au tableau, qui les prend.
- **Vaincre** : vaincs des créatures d’une espèce une fois la commande prise.
- **Explorer** : va jusqu’à un lieu, puis reviens. Le chat te dit quand tu y es.

Une commande rapporte des pièces et de la **réputation**. À 15 de réputation, puis 40, les tableaux
affichent de plus grosses commandes, mieux payées.
