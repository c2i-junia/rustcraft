# Les structures

Le monde contient des villages en surface, trois sortes de donjons de la surface jusqu’à la lave, trois grandes structures rares, des épaves sur le fond de la mer avec un trésor enterré à proximité, et l’antre de la Mère des Braises. Leurs coffres sont remplis à la génération du monde.

## Comment fonctionne le butin

Chaque coffre et chaque tonneau a 27 emplacements. Chaque ligne de sa table est tirée séparément : d’abord la chance, puis une quantité entre les deux nombres. Un coffre peut contenir beaucoup de lignes ou aucune. Le contenu d’un conteneur est fixé par la graine du monde et sa position.

## Villages

Il y a au plus un village par zone de 512 x 512 blocs, avec une chance de 4 sur 5. Un village a besoin d’une terre sèche et assez plate sous la hauteur 76, bien à l’intérieur d’un biome qui a un style de village, loin des arbres géants de la jungle. Il s’étend à 64 blocs de son centre au plus.

### Styles

{{table structures.styles | Style | Biomes | Matériaux | Plaines | Murs en planches de chêne, poteaux en bûches de chêne, toits de chaume ; rues de gravier | Savane | Murs en pisé, poteaux et sols en acacia, toits de chaume ; rues de gravier | Désert | Murs en pisé, sols en pierre taillée, poteaux et toits en brique ; rues de sable | Enneigé | Planches et bûches d’épicéa, toits d’épicéa ; rues de gravier}}

Les jungles, les montagnes, les pics de glace, les mers et les rivières n’ont pas de villages.

### Bâtiments

Un puits se dresse sur une place au centre. Des rues partent de 2 à 4 de ses côtés, se ramifiant jusqu’à 5 fois, avec un lampadaire tous les 9 blocs. Jusqu’à 14 bâtiments les bordent :

| Bâtiment | Fréquence | Maximum par village |
|---|---:|---:|
| Petite maison | 40 | illimité |
| Champ (terre labourée plantée de seigle) | 15 | 4 |
| Grande maison | 14 | illimité |
| Grenier | 10 | 2 |
| Enclos | 9 | 2 |
| Forge | 7 | 1 |

La « fréquence » est le poids avec lequel chaque bâtiment est tiré, sur 95.

### Enclos

Chaque enclos contient 2 à 4 animaux, choisis parmi ceux du style du village :

- Plaines : [[mob:Sheep|moutons]], [[mob:Pig|cochons]], [[mob:Chicken|poules]], [[mob:Cow|vaches]]
- Savane : [[mob:Cow|vaches]], [[mob:Goat|chèvres]], [[mob:Chicken|poules]]
- Désert : [[mob:Goat|chèvres]], [[mob:Chicken|poules]]
- Enneigé : [[mob:Sheep|moutons]], [[mob:Rabbit|lapins]]

### Villageois

Chaque maison, petite ou grande, a un villageois. Leurs métiers suivent l’ordre dans lequel les maisons ont été construites : [[mob:Farmer|Fermier]], [[mob:Smith|Forgeron]], [[mob:Cartographer|Cartographe]], [[mob:Fisher|Pêcheur]], [[mob:Shepherd|Berger]], [[mob:Librarian|Bibliothécaire]], [[mob:Healer|Guérisseur]], [[mob:Mason|Maçon]], puis on recommence, chaque maison avec le poste de travail de son villageois. Un tableau des commandes se dresse près du puits. Ils se promènent autour de chez eux le jour et rentrent la nuit. Rien ne peut leur faire de mal et les hostiles les ignorent. Le cartographe vend la direction du donjon le plus proche. Voir [[guide:trading|le commerce]].

### Butin des villages : forge

{{table structures.forge | Objet | Chance | Quantité}}

### Butin des villages : grenier

{{table structures.granary | Objet | Chance | Quantité}}

### Butin des villages : maisons et autres bâtiments

{{table structures.house | Objet | Chance | Quantité}}

## Donjons

Chaque zone de 256 x 256 blocs peut contenir un donjon de chaque sorte. Leur butin est meilleur plus ils sont profonds. Les mondes sauvegardés avant l’arrivée des donjons n’en ont aucun.

| Donjon | Chance par zone | Où | Conteneurs | Gardiens |
|---|---:|---|---|---|
| Ruine | 50  % | Sur une terre plate et sèche, sous les montagnes, loin des villages | 3 coffres, 3 tonneaux | 4 [[mob:Bramble|Ronces]], 3 [[mob:Gnawer|Rongeurs]] |
| Crypte | 75  % | Au flanc d’une paroi de grotte, y 4 à 50 (y 20 à 50 dans un ancien monde) | 2 coffres, 1 tonneau | 6 [[mob:Gnawer|Rongeurs]] |
| Sanctuaire | 60  % | Au flanc d’une grotte près de la lave, y -55 à -47 (y 9 à 17 dans un ancien monde) | 3 coffres | 4 [[mob:Roller|Rouleurs]], 2 [[mob:Cinderling|Escarbilles]] |

- **Ruine** : une salle sans toit aux murs brisés. Une [[Ladder|échelle]] descend vers une cave.
- **Crypte** : une nef entre deux rangées de tombes, avec une chambre derrière.
- **Sanctuaire** : une salle de piliers d’[[Obsidian|obsidienne]] entre deux canaux de lave, un autel au fond. Il contient aussi un [[GoldBlock|bloc d’or]] et deux [[BronzeBlock|blocs de bronze]]. Il se trouve dans le [[guide:depths|palier de la Fournaise]], donc ses gardiens sont deux fois plus forts.

La zone qui contient l’antre de la Mère des Braises n’a ni crypte ni sanctuaire.

### Gardiens

Chaque gardien a sa place dans le plan du donjon. Un donjon se réveille tant qu’un joueur est à moins de 36 blocs. Toutes les 2 secondes, il a alors 1 chance sur 4 d’envoyer un gardien à l’une de ses places, davantage dans les paliers plus profonds (multiplié par la force du palier).

- Les gardiens n’ont pas besoin d’obscurité, contrairement aux autres hostiles.
- Un gardien n’apparaît jamais à moins de 8 blocs d’un joueur, ni là où un joueur peut voir la place.
- Un donjon contient au plus 5 hostiles à la fois (moins s’il a moins de places), multiplié par la force du palier.
- Rien n’apparaît en mode Paisible.

**Pour arrêter les gardiens**, pose une [[Torch|torche]], une [[Lantern|lanterne]] ou un [[Campfire|feu de camp]] allumé à moins de 3 blocs de chaque place, ou comble la place avec n’importe quel bloc.

### Les maîtres des donjons

En plus de ses gardiens, chaque donjon abrite un maître dans sa salle principale : un combat entre les hostiles ordinaires et la Mère des Braises. Il apparaît dès qu’un joueur approche à moins de 36 blocs, et sa santé s’affiche dans une barre en haut de l’écran pendant le combat.

| Donjon | Maître | Santé | Son pouvoir | Il laisse |
|---|---|---:|---|---|
| Ruine | [[mob:Thornwarden]] | 90 | Ses épines ralentissent fortement et empoisonnent qui se tient à moins de 6 blocs, toutes les 7 secondes | [[Thornblade]] |
| Crypte | [[mob:HollowKing]] | 70 | Il sort des ombres derrière un joueur qu’il ne peut atteindre, toutes les 6 secondes ; son toucher affaiblit | [[GravediggerMattock]] |
| Sanctuaire | [[mob:ObsidianSentinel]] | 120 | Le sol entre en éruption autour d’elle, projetant et brûlant qui est à moins de 5 blocs, toutes les 8 secondes ; elle lance des braises de loin | [[EmberCharm]] |

- Un maître ne s’éloigne jamais de plus de 20 blocs de l’endroit où il est apparu : fuis plus loin, et il y retourne et se soigne.
- Vaincu, il laisse son objet, introuvable ailleurs, et ne revient jamais dans ce donjon, même après un rechargement. Chaque donjon a le sien.
- Laissé seul, loin de tout joueur, il s’en va et revient intact.
- Rien n’apparaît en mode Paisible.

### Butin des ruines

{{table structures.ruin | Objet | Chance | Quantité}}

### Butin des cryptes

{{table structures.crypt | Objet | Chance | Quantité}}

### Butin des sanctuaires

{{table structures.sanctuary | Objet | Chance | Quantité}}

## Grandes structures

Plus rares et bien plus grandes que les donjons, les grandes structures valent une expédition : environ une zone de 256 x 256 blocs sur 30 à 50 en contient une de chaque sorte, là où se trouve son terrain. Une zone qui en contient une n’a aucun autre donjon. Chacune a ses gardiens, son maître, des coffres, et une chambre forte murée de [[Wardstone|pierre de garde]], que rien ne brise, derrière une [[VaultDoor|porte de chambre forte]] qu’aucune main n’ouvre : seul le signal de son énigme l’ouvre. Un levier dans chaque chambre forte rouvre sa porte de l’intérieur. Un monde sauvegardé avant leur arrivée n’en a que dans les zones qu’il n’avait pas encore générées.

| Structure | Où | Gardiens | Maître |
|---|---|---|---|
| Temple ensablé | Dans le désert, à moitié sous le sable | [[mob:Dunelurker]] | [[mob:Dunecaller]] |
| Forteresse déchue | Sur les montagnes, sur trois étages | [[mob:Gnawer|Rongeurs]], [[mob:Roller|Rouleurs]], [[mob:Bramble|Ronces]] | [[mob:IronCastellan]] |
| Cité engloutie | Sur le fond de la mer, à au moins 15 blocs de profondeur | [[mob:Drowner]] | [[mob:Tidecaller]] |

- **Temple ensablé** : quatre obélisques coiffés d’or se dressent sur une terrasse ; un escalier descend un puits jusqu’à un couloir piégé. Ses plaques de pression déclenchent les éjecteurs de ses murs, qui tirent des flèches dans les jambes (passe par le milieu), et une fosse au fond garni de cactus le traverse. Puis la grande salle, et sur son mur du fond la porte de la chambre forte entre quatre leviers, chacun au-dessus d’un éjecteur et sous un glyphe. Un seul levier ouvre la porte : le temple honore le soleil, comme ses obélisques et la mosaïque de sa salle. Les autres tirent des flèches.
- **Forteresse déchue** : une enceinte en ruine avec quatre tours et un châtelet autour d’une cour, et un donjon : la salle des gardes, la caserne au-dessus, et la salle du maître au sommet, une échelle dans son angle. La chambre forte saille au fond de cette salle. Sa porte s’ouvre tant que quelque chose pèse sur la plaque de la niche à côté, trop basse pour qu’on y entre : jettes-y un objet.
- **Cité engloutie** : des maisons noyées autour d’une place, une avenue de colonnes brisées, et un dôme de verre qui garde son air. On y entre par un passage noyé sous son socle, par l’avant, qui remonte en bassin au milieu de son sol. Dans le dôme, la porte de la chambre forte se tient entre quatre leviers sous quatre couleurs ; le bon est de la couleur de l’étoile de la place. Les autres déversent de l’eau.

| Maître | Santé | Son pouvoir | Il laisse |
|---|---:|---|---|
| [[mob:Dunecaller]] | 100 | Tant qu’il combat, un [[mob:Dunelurker]] sort du sol à ses côtés toutes les 10 secondes, tant qu’il y en a moins de 3 près de lui ; ses coups ralentissent | [[Sunreaver]] |
| [[mob:IronCastellan]] | 140 | Son bouclier pare les coups venus de face ; toutes les 5 secondes, il repousse et affaiblit fortement qui est à moins de 3,5 blocs | [[CastellanSignet]] |
| [[mob:Tidecaller]] | 110 | Toutes les 7 secondes, son ressac attire vers elle qui elle voit à moins de 12 blocs, et le ralentit | [[TidePearl]] |

### Butin des temples ensablés

{{table structures.temple | Objet | Chance | Quantité}}

### Butin des forteresses déchues

{{table structures.fortress | Objet | Chance | Quantité}}

### Butin des cités englouties

{{table structures.sunken_city | Objet | Chance | Quantité}}

### Butin des chambres fortes

Les coffres des chambres fortes, les plus riches du monde : les parchemins des enchantements rares, des diamants, et parfois une [[MotherEmber]].

{{table structures.vault | Objet | Chance | Quantité}}

## Épaves et trésors enterrés

Chaque zone de 320 x 320 blocs a 70  % de chances d’avoir une épave, sur un fond marin de 9 à 40 blocs de profondeur. Son coffre, sous le pont de la poupe, contient toujours une [[TreasureMap|carte au trésor]] en plus de son butin.

La carte mène à un coffre enterré à 2 blocs sous le sol, à 24 à 72 blocs de l’épave, sur une rive ou dans une eau peu profonde quand il y en a une près. Tant que tu portes la carte, l’endroit est marqué d’une croix rouge nommée « X » sur tes cartes. Creuse là pour trouver le coffre.

### Coffre d’épave

{{table structures.shipwreck | Objet | Chance | Quantité}}

### Trésor enterré

{{table structures.treasure | Objet | Chance | Quantité}}

## L’antre de la Mère des Braises

Chaque monde avec des donjons a un antre, une grande caverne au niveau de la lave autour d’un lac de lave, où dort le boss du jeu. Une [[DepthsCompass|boussole des profondeurs]] y mène. Voir [[guide:ember-mother|la Mère des Braises]].

## Trouver les structures

Tape /locate suivi d’un nom pour obtenir la plus proche (voir [[guide:commands|les commandes]]) :

| Structure | Commande |
|---|---|
| Village | /locate village |
| Ruine | /locate ruin |
| Crypte | /locate crypt |
| Sanctuaire | /locate sanctuary |
| Temple ensablé | /locate temple |
| Forteresse déchue | /locate fortress |
| Cité engloutie | /locate sunken_city |
| Épave | /locate shipwreck |

Sans commandes, explore : un village est ajouté à tes points de passage quand tu t’en approches à moins de 48 blocs, un donjon à moins de 8 blocs, l’antre à moins de 40. Le cartographe vend aussi la direction du donjon le plus proche, et parle de la grande structure la plus proche s’il en connaît une à moins de 2048 blocs. /locate cherche une grande structure jusqu’à 4096 blocs.
