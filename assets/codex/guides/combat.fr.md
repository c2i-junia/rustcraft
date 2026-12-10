# Combat

Un coup ne fait tous ses dégâts que lorsque ton arme a fini de recharger. Attends entre deux coups, frappe en tombant pour un coup critique, et laisse l’armure et un bouclier encaisser ce que les créatures te rendent. Chaque arme est listée sur la [[page:weapons|page des armes]], chaque pièce d’armure sur la [[page:armour|page des armures]].

## Mêlée

Clic gauche sur une créature à portée pour la frapper. Une épée, une [[Spear|lance]], la masse et une [[Dagger|dague]] ne font que frapper : elles ne cassent aucun bloc, sauf un lit. Les dégâts d’un coup se calculent en quatre étapes :

1. **Les dégâts de l’arme** : 1 à mains nues ou avec tout ce qui n’est pas une arme, plus 1 par niveau de Tranchant.
2. **Les effets** : [[effect:Strength|Force]] ajoute 3 par niveau, [[effect:Weakness|Faiblesse]] en retire 2 par niveau, sans jamais descendre sous 1.
3. **La recharge** : un coup complet fait tout, un coup donné aussitôt seulement un cinquième. Entre les deux, elle croît avec le carré de la charge : à moitié rechargée, 40 %.
4. **Un coup critique** multiplie le résultat par 1,5. Tout coup fait au moins 1.

### Armes et recharge

Maintenir le bouton frappe de nouveau dès que l’arme a rechargé. Changer d’objet fait repartir la recharge de zéro. Une main nue recharge en 0,4 s.

{{table combat.melee | Arme | Dégâts | Recharge | Dégâts par seconde | Usure par coup | Durabilité | Aucune | Jamais}}

Les épées font 4, les haches 6 et les autres outils 2, plus 1 pour la pierre ou le bronze, 2 pour le fer et 3 pour le diamant ; le bois et l’or n’ajoutent rien. La pioche représente la pelle et la houe, qui frappent pareil.

### Coups critiques

Un coup rechargé à 90 % au moins pendant que tu **tombes** (en l’air, en descendant, sans voler ni nager) est critique : **dégâts x1,5**. Saute, puis frappe pendant la descente.

### Balayages

Un coup d’épée rechargé à 90 % au moins pendant que tu es **au sol** balaie aussi : toute autre créature à moins de 2 blocs de la cible, et devant toi, subit un tiers des dégâts (au moins 1).

### Portée et recul

- Tu atteins les créatures à **3 blocs** de tes yeux, ou **5 avec une lance**.
- Un coup complet repousse la créature à 6 blocs par seconde, un coup précipité à moitié moins. La masse repousse 2,2 fois plus loin.
- Une créature que tu touches ne peut plus être blessée pendant 0,5 s, et un animal que tu touches s’enfuit pendant 5 s.
- Un coup sur un autre joueur est jugé là où ton écran le montrait, jusqu’à 300 ms en arrière : ton ping ne te fait pas manquer un joueur que tu touches à l’écran. S’il est blessé, paré par un bouclier ou encore à l’abri d’un coup se juge tel que c’est maintenant, et un joueur passé derrière un mur ou hors de portée depuis n’est pas touché.
- Un coup que le serveur confirme fige l’image un instant, plus longtemps pour un coup critique, un bouclier renversé ou un coup fatal, et jette des étincelles du côté touché : blanches, dorées pour un coup critique, bleues pour un coup arrêté par un bouclier, des éclats de bois pour un bouclier renversé. Un coup que tu reçois montre son côté par une marque rouge autour du viseur. Chaque arme siffle quand elle frappe et laisse une traînée de sa lame, à la couleur de ton équipe, et un coup sonne selon l’armure qu’il touche.
- L’aboiement du [[mob:Stumpling|Souchon]] pare les coups de face. Une hache écarte sa garde pendant 4 secondes, et les haches lui infligent 1,5 fois leurs dégâts.

### Usure des armes

Chaque coup qui porte use une épée, la masse ou la [[Dagger|dague]] de 1, et tout autre outil de 2 : une hache ou une pioche utilisée comme arme s’use deux fois plus vite. La lance et la hache de jet ne s’usent jamais. Répare les armes usées à l’[[Anvil|enclume]] (voir [[page:enchanting|enchantement et enclume]]).

## Lames croisées

La règle /gamerule combat choisit comment les joueurs se battent : **crossed** (par défaut) ou **classic**. Tout ce qui précède décrit les règles classiques ; sous les lames croisées, que chaque monde suit à moins qu’un opérateur ne choisisse classic, une arme se bat ainsi.

### Cadence

- Plus de coups précipités : un clic ne frappe qu’une fois l’arme rechargée, toujours à pleins dégâts. Un clic jusqu’à 0,15 s trop tôt est gardé et frappe dès qu’il le peut.
- La jauge de recharge sous le viseur devient **dorée** une fois pleine, pendant 0,25 s : un coup dans cette fenêtre enchaîne. Le troisième coup enchaîné est un **coup final** : il s’arme pendant 0,12 s, ce que ton adversaire voit, projette deux fois plus loin et vers le haut, étourdit plus longtemps, et ton coup suivant attend 0,2 s de plus.
- Un coup en l’air après 0,25 s de chute ou de saut est **aérien** : dégâts x1,25. Les coups critiques en sautant disparaissent.

### Coup tenu

Maintiens le bouton 0,26 s pour charger le coup tenu de ton arme ; la lame luit d’or pour tout le monde. Relâche après 0,44 s de charge, 0,7 s de maintien en tout, et il frappe, une fois l’arme rechargée (voir Arsenal plus bas ; l’épée **fend** : un pas d’escrimeur d’un bloc et demi le long du sol, puis un coup lourd, dégâts x1,35, projeté à 8 blocs par seconde, 45 de posture ; relâchée en l’air, la fente est abandonnée). Relâche plus tôt et seul le premier coup a frappé. Lever ta garde pendant la charge est une **feinte** : elle te coûte 15 de posture.

Pendant que tu charges, tu marches à environ deux tiers de ta vitesse, sauf avec une lance. Ton arme se ramène en arrière dans ta main et la jauge sous le viseur se remplit d’ambre ; la charge pleine, la jauge passe à l’or, l’arme tremble et un déclic retentit. Tant que ton clic casse le bloc visé, comme une hache sur un arbre, tu mines et rien ne se charge.

### Garde et parade

- Maintiens le bouton d’utilisation avec une épée, une lance ou une dague, sans bouclier dans la main gauche, pour lever ta **garde** : levée aussitôt, elle **réduit de moitié les dégâts** de tout coup venu de ta moitié avant, qui ne t’étourdit pas, et tu marches au tiers de ta vitesse. Elle n’arrête pas les tirs.
- Une garde levée **0,17 s ou moins** avant un coup est une **parade parfaite** : toujours la moitié des dégâts, mais aucune posture perdue, un éclat doré et un carillon, et ton assaillant chancelle 0,6 s. Ton coup suivant sur lui dans les 1,1 s est une **riposte** : dégâts x1,5.
- Un bouclier arrête tous les dégâts. Il se lève aussitôt lui aussi, et perd deux fois moins de posture. Sa parade parfaite ne fait chanceler personne, mais renvoie une flèche d’où elle vient.
- Contre les créatures aussi, la garde réduit un coup de moitié et le bouclier l’arrête ; une parade parfaite fait attendre la créature avant qu’elle ne frappe de nouveau.

### Posture

Ta posture compte 100 points, montrés sous la jauge de recharge tant qu’elle n’est pas pleine. Chaque coup que ta garde reçoit l’entame : 18 pour un coup simple, 30 pour un coup final, 45 pour une fente, 35 pour une taille, 40 pour un plongeon ou un coup lourd de créature ; une hache entame 1,6 fois plus, un bouclier deux fois moins. Deux tailles d’une hache brisent une garde pleine : aucune autre arme n’y parvient en deux coups. Elle revient à 28 par seconde après 0,9 s hors de garde. À 0, ta **garde est brisée** : tu chancelles 0,95 s, un coup sur toi dans les 1,3 s est une riposte, et ta posture revient à 55. Cela remplace les 5 secondes pendant lesquelles un bouclier était renversé.

### Étourdissement

Un joueur frappé par un autre n’a plus de moment intouchable : il est **étourdi** à la place, 0,23 s après un coup simple, 0,52 s après un coup final et 0,48 s après un coup tenu. Étourdi ou chancelant, il ne peut ni frapper, ni garder, ni glisser, et se déplace lentement. Chaque coup d’un enchaînement fait 15 % de moins que le précédent (x0,85, x0,72...), jusqu’à ce que la cible soit de nouveau au sol et plus étourdie. Les coups des créatures, les chutes et le feu laissent toujours un moment intouchable.

### Recul vivant

- Un coup **ajoute** sa poussée à ton élan au lieu de le remplacer : courir vers ton adversaire en reprend une part, un coup en l’air par-dessus un autre envoie plus loin. Un coup simple projette à un bloc et quart environ, un coup final à neuf. S’accroupir ne le divise plus par deux.
- Projeté, tiens une direction pour infléchir le vol : dans son sens tu voles un cinquième plus loin, à contresens un cinquième moins loin, en travers un peu de ce côté.
- **Réception** : projeté, appuie sur la touche de glissade et de roulade moins de 0,22 s avant de toucher le sol et tu te relèves aussitôt d’une roulade, du côté que tu tiens, sans plus d’étourdissement, l’enchaînement de coups terminé et intouchable 0,22 s. Pas besoin de genouillères. Elle réduit aussi la chute de moitié, sauf dans La Passe, où rien ne l’amortit.
- **Écrasé contre un mur** : projeté dans un mur à plus de 6,5 blocs par seconde (un coup final, un coup tenu, la masse), tu t’y écrases dans la poussière et les éclats : à terre 0,65 s, sans pouvoir bouger ni frapper, et le prochain coup que tu prends dans les 1,1 s est une riposte. Les créatures que tes coups projettent dans un mur s’y écrasent aussi : elles restent sonnées un moment et prennent x1,5 de ton coup suivant.

### Coups d’élan

- **Élan** : un coup porté en courant vers ton adversaire frappe plus fort et projette plus loin, jusqu’à 30 % de plus : rien au pas, d’autant plus que tu vas vite vers lui, tout à partir de 16 blocs par seconde (une glissade en descente, une ruée des Ailes d’Orage, un balancement du grappin). Un coup moins de 0,4 s après un saut contre un mur gagne au moins 15 %. Un coup qui gagne 10 % ou plus éclate en braises chaudes avec un choc plus lourd. La fente de l’épée est son propre pas et ne gagne rien de plus.
- **Esquive** : au sol avec une épée, une hache, une lance, la masse ou une dague, la touche de glissade et de roulade te fait faire un pas de 3 blocs (2 avec une dague) du côté que tu tiens, ou en arrière si tu ne tiens rien, et aucun coup d’un joueur ne te touche pendant 0,15 s. Tu peux esquiver depuis ta garde, pas quand tu es étourdi, et une fois toutes les 0,65 s. En sprintant, la touche fait toujours glisser, si tu portes les jambières de glisse. Aucun accessoire requis ; là où les glissades sont interdites, l’esquive l’est aussi.
- **Fauchage** : glisser dans un joueur le fauche, une fois par glissade : 2 points de dégâts, soulevé et étourdi 0,4 s.
- **Plongeon** : en l’air, à au moins un bloc et demi du sol, tiens la touche pour t’accroupir et clique avec une arme de mêlée : tu plonges droit vers le bas à 24 blocs par seconde. Là où tu atterris, une onde de choc secoue joueurs et créatures à moins de 2,8 blocs : x1,2 les dégâts de ton arme (7 avec une épée en fer), 40 de posture à une garde, 0,56 s d’étourdissement, projetés en haut et au loin. Aucune garde ne le pare parfaitement. Tu récupères ensuite 0,26 s, sans pouvoir frapper, te garder ni esquiver. Un saut depuis un sol plat est trop bas pour plonger.

### Arsenal

Chaque arme a son coup bref, son coup tenu, son plongeon et son bouton d’utilisation :

- **Épée** : simple, simple, coup final ; tenue, la fente. Un coup plein au sol fauche aussi les joueurs à côté de sa cible et devant toi : un tiers du coup chacun.
- **Hache** : tenue, une **taille** (dégâts x1,25, 35 de posture, 56 avec le poids de la hache) : deux brisent une garde pleine. Son plongeon frappe le sol et entame une garde comme ses coups. Le bouton d’utilisation **accroche** au lieu de garder : une garde ou un bouclier levé face à toi est écarté 1,5 s, une fois toutes les 2,5 s.
- **Lance** : ses coups portent à 5 blocs ; tenue, une **charge** dont les dégâts croissent avec ta vitesse vers l’adversaire, jusqu’au double à 13 blocs par seconde (moitié plus en sprint). Son plongeon est un **piqué** : dégâts x1,5 à moins de 2 blocs. Sa longue garde repousse qui la frappe.
- **Masse** : des coups lents qui projettent 2,2 fois plus loin ; tenue, un **séisme** qui secoue joueurs et créatures à moins de 3 blocs de tes pieds (dégâts x0,8, projetés en l’air), au sol seulement. Son plongeon **écrase** plus fort de plus haut : +10 % par bloc de chute au-delà d’un bloc et demi, jusqu’au double. Elle n’a pas de garde (un bouclier se lève toujours), mais elle tient bon pendant son élan : de sa charge jusqu’à 0,35 s après son coup, les coups que tu prends blessent sans étourdir ni projeter.
- **[[Dagger|Dague]]** : rapide (0,3 s), légère, et **deux fois plus forte dans le dos** : un coup à moins de 60° de l’arrière de ton adversaire. Tenue, elle est **lancée** : dégâts x1,5 là où elle touche, et elle y retombe telle quelle, à ramasser. Son plongeon est celui de l’épée, et son esquive fait 2 blocs.
- **Bouclier en main** : un coup bref **cogne** : peu de dégâts, une poussée, et l’adversaire chancelle 0,25 s.
- **Main nue** : un coup bref **bouscule** : 1 point et une forte poussée, de quoi jeter un adversaire dans le vide.

### Pour le public

- **Barres de duel** : quand deux joueurs ont échangé des coups à moins de 8 blocs l’un de l’autre pendant 3 secondes, sans personne d’autre dans leur combat, des barres apparaissent en haut de l’écran : le nom, la santé et la posture de chacun, et les coups qu’il a enchaînés (à partir de 2, avec au plus 1,5 s entre deux). Elles partent 4 secondes après le dernier échange. Tu vois ton propre duel, sinon celui du joueur que tu regardes, sinon le plus proche à moins de 32 blocs.
- **Temps forts** : une ligne à gauche de l’écran pendant 4 secondes dit qui a fait quoi à qui : une parade parfaite punie d’une riposte dans les 1,5 s, une garde brisée, un écrasement contre un mur, un plongeon, et une éjection (un joueur frappé hors d’un rebord qui chute de 4 blocs). Tu vois ceux où tu es, ceux du joueur que tu regardes, et ceux à moins de 32 blocs.
- **Caméra de duel** : quand la caméra de spectateur d’un mini-jeu suit un joueur en duel, elle cadre les deux combattants de côté, se rapproche un instant après une parade parfaite, et ralentit sur le coup fatal.
- **Killcam** : abattu par un autre joueur, tu revois les 3 dernières secondes par ses yeux avant l’écran de mort. Saute ou clique pour la passer.
- **[[mob:TrainingDummy|Mannequin d’entraînement]]** : un mannequin, par son œuf d’apparition en Créatif, qui ne tombe jamais et te dit au-dessus de ta barre les dégâts de chaque coup et comment il a tenu le rythme de la fenêtre dorée. Un clic droit accroupi le fait rendre les coups lentement, pour travailler ta garde et ta parade.
- **Duel** : dans la salle d’attente de La Cage, l’option **Règles : Duel** fait d’une partie à deux un duel en croisant le fer : au meilleur des 3 manches, sans projection dont tomber ni centre à prendre, une santé qui ne revient pas, et une manche gagnée par le dernier debout, ou au temps par le plus de santé. Son panneau compte les duels gagnés par chaque joueur.

## Armes à distance

Maintiens le bouton d’utilisation (clic droit) pour bander, relâche-le pour tirer.

### Arc

Un [[Bow|arc]] est tendu à fond après 1 seconde ; relâché avant 0,15 s, il ne tire rien. La flèche vole jusqu’à 42 blocs par seconde et retombe en courbe. Chaque niveau de Puissance de l’arc ajoute 1 dégât. Chaque tir consomme une [[Arrow|flèche]] et use l’arc de 1. Pendant que tu bandes, tu marches à 40 % de ta vitesse.

{{table combat.arrows | Tension | Dégâts de la flèche}}

### Arbalète

Une [[Crossbow|arbalète]] met 1,25 s à se charger et ne tire qu’une fois entièrement chargée. Son [[Bolt|carreau]] fait toujours **11 dégâts** et traverse 2 créatures avant de s’arrêter dans une troisième.

### Hache de jet

La [[ThrowingAxe|hache de jet]] se ramène en arrière jusqu’à 0,6 s puis se lance : 4 dégâts pour un jet rapide, 8 pour un jet complet. Elle tombe au sol telle quelle, pour être ramassée de nouveau. En mêlée, elle frappe pour 5 au rythme d’une hache.

### Potions jetables

La [[SplashPoisonPotion|potion jetable de poison]], la [[SplashSlownessPotion|potion jetable de lenteur]] et la [[SplashWeaknessPotion|potion jetable de faiblesse]] se lancent comme la hache de jet (0,6 s pour un jet complet) et éclatent là où elles atterrissent. Elles ne font aucun dégât elles-mêmes : tous ceux qui sont à moins de 4 blocs reçoivent l’effet, en entier au centre et à moitié au bord. Voir l’[[page:alchemy|alchimie]].

Les flèches, les carreaux et les haches lancées touchent les joueurs comme les créatures, et un bouclier les arrête. En créatif, tirer ne consomme aucune munition.

## Bouclier

Maintiens le bouton d’utilisation pour lever un [[Shield|bouclier]]. Il met 0,25 s à se lever, et tant qu’il est levé tu marches à mi-vitesse et tu ne peux pas sprinter.

- Il arrête tous les coups et tirs venant de ta **moitié avant**, mesurée à plat sur le sol.
- Il s’use des dégâts qu’il arrête (au moins 1 par coup) : 336 points en tout.
- La charge d’un [[mob:Roller|Rouleur]] ou le coup de la [[mob:EmberMother|Mère des Braises]] le fait tomber pendant 5 secondes.
- Il ne fonctionne que **dans une main** : la main principale, ou la **main gauche** tant que la principale tient une épée, une hache, une lance, la masse, une dague ou rien, donc tu peux te battre et parer en même temps. Ailleurs dans la barre, il ne fait rien.
- On ne peut pas le lever à cheval, en bandant un arc ou en tenant de la nourriture.

## Armure

Chaque point d’armure absorbe **4 %** d’un coup. Chaque niveau de Protection sur n’importe quelle pièce en ajoute 1 % de plus. Les points d’armure comptent jusqu’à 20, et le total ne dépasse jamais 90 %. Ce qui est absorbé sous un point entier est reporté sur le coup suivant, si bien que la réduction est exacte à la longue.

{{table combat.armour | Matériau | Casque | Plastron | Jambières | Bottes | Armure complète | Absorbé | Cuir | Bronze | Fer | Diamant}}

Une armure de diamant complète avec Protection III sur les quatre pièces absorbe 76 + 12 = 88 % d’un coup.

### Durabilité

Chaque coup que l’armure réduit use de 1 chaque pièce que tu portes.

{{table combat.durability | Matériau | Casque | Plastron | Jambières | Bottes | Cuir | Bronze | Fer | Diamant}}

### Ce que l’armure ne réduit pas

L’armure absorbe les coups et les projections des créatures, les flèches, le feu et la lave. Elle ne fait **rien** contre les chutes, le vide, la noyade, la famine ou le poison. Voir [[guide:health|santé et faim]].

## Créatures hostiles et difficulté

La difficulté du monde change la force des coups des hostiles. En **Paisible**, il n’y en a aucun. **Facile** réduit à peu près un coup de moitié (la moitié, plus 1), **Difficile** y ajoute encore la moitié. Sous terre, un hostile né dans les Profondeurs est 1,5 fois plus fort et un hostile né dans la Fournaise deux fois plus fort, avant l’application de la difficulté (voir [[guide:depths|les profondeurs]]).

{{table combat.strikes | Créature | Facile | Normale | Difficile}}

Dégâts d’un coup en surface, en points de santé (2 par cœur), avant l’armure. Chaque créature est décrite sur la [[page:creatures|page des créatures]].

## Expérience

Une créature que tu tues laisse une orbe d’expérience. Seuls les hostiles, le [[mob:Mossback|Moussecaille]] et les poissons en donnent : les autres animaux et les villageois n’en donnent aucune. Les hostiles nés dans les Profondeurs en donnent 1,5 fois plus, dans la Fournaise deux fois plus.

{{table combat.experience | Créature | Expérience}}

Dépense l’expérience à la [[EngravingTable|table de gravure]] et à l’[[Anvil|enclume]].

## Au combat à cheval

Quand tu montes un [[mob:Horse|cheval]], un [[mob:Donkey|âne]] ou un [[mob:Mule|mulet]], ta monture prend la moitié de chaque coup qu’une créature te destine, arrondie au supérieur, et tu subis le reste : un coup de 3 fait 2 à la monture et 1 à toi. On ne peut pas lever un bouclier en selle. Voir [[guide:animals|apprivoiser, élever et monter]].
