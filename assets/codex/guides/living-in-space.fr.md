module: space
# Vivre dans l’espace

Là-haut, dans [[guide:space|la Voûte et le Vide]], il n’y a pas d’air à respirer. Avec un scaphandre, une fusée à soi et une pièce bien fermée, un joueur en survie peut monter, se poser sur la Pâle et y rester. Rien de tout cela ne change le monde sous y 1 000.

## L’air

L’air se raréfie à mesure que le poids s’efface. Un peu au-dessus de y 1 000, il est trop rare pour être respiré : la jauge d’air se vide comme sous l’eau, puis on suffoque. Il en va de même dans le Vide et sur la Pâle, qui n’a pas d’air à elle. Redescendez sous l’air rare et vous respirez de nouveau. En créatif, l’air ne manque jamais.

## Le scaphandre

Portez les quatre pièces, le [[SpaceHelmet|casque spatial]], la [[SpaceSuit|combinaison spatiale]], le [[SpaceTrousers|pantalon spatial]] et les [[SpaceBoots|bottes spatiales]], et la tenue emporte une bouteille de cinq minutes d’air. Elles se fabriquent avec du cuivre, du fer, du verre, de la laine et du cuir, et protègent moins que le fer.

- Là où l’on ne respire pas, on respire la bouteille, et la jauge d’air reste pleine tant qu’elle dure. Une jauge au-dessus de la barre d’objets la montre ; sous le quart, elle passe au rouge et une alarme sonne une fois.
- Partout où l’air se respire, au sol, dans une pièce remplie ou dans un cockpit scellé, la bouteille se remplit en quelques secondes.
- Trois pièces ne font pas une tenue : elles n’emportent pas de bouteille.

## Les pièces scellées

Une pièce fermée de tous côtés garde l’air. Tout bloc plein la ferme, le verre et les vitres aussi, de même qu’une porte ou une trappe fermée ; une dalle, un escalier, une torche ou une échelle laisse un trou. Une pièce peut tenir jusqu’à 4 096 cases d’air.

- Le [[AirGenerator|générateur d’air]] brûle de la [[Ice|glace]] et de la neige comme un four brûle du charbon, et remplit la pièce où il se trouve : une grande pièce en moins de deux minutes, un bloc de glace brûlant vingt secondes. Son écran dit combien de cases tient la pièce et à quel point elle est pleine, ou qu’elle n’est pas étanche.
- Le [[AirRegenerator|régénérateur d’air]] remplit sa pièce avec du [[guide:electricity|courant]] au lieu de glace : il consomme 1 kW et ajoute deux fois moins d’air qu’un générateur d’air, une grande pièce en moins de quatre minutes, plus lentement quand son réseau est sous-alimenté. Sa grille vous fait face quand vous le posez, et souffle dans la pièce devant elle, ou dans une pièce à côté quand cette case est murée. Il lui faut une pièce étanche : dans une pièce pleine d’air, il ne demande aucune puissance, et sans pièce étanche il dit *Pas étanche*. Sur un véhicule, il ne fait rien.
- Une fois la pièce pleine, ôtez le casque : vous respirez son air, et la bouteille se remplit.
- Cassez un mur, ou ouvrez une porte sur le vide, et la pièce fuit : son air s’échappe en sifflant, et ce qui traîne au sol est emporté vers le trou.
- Une porte entre deux pièces partage leur air quand elle s’ouvre.

## Le sas

Construisez une petite pièce entre deux portes, l’une vers la base, l’autre vers le vide, et posez une [[AirPump|pompe à air]] dans son mur, le dos au sas et la face vers la base. Tant que le signal l’alimente (un levier, un bouton), elle pousse l’air du sas dans la base.

1. Dans le sas, fermez la porte intérieure et actionnez la pompe jusqu’à ce que le sas soit vide.
2. Ouvrez la porte extérieure : rien ne fuit, il ne restait pas d’air. Sortez, ou entrez et refermez-la.
3. Ouvrez la porte intérieure : le sas prend un peu de l’air de la base, que le générateur rend.

## Vivre là-haut

- **Manger.** Les cultures, les baies et les pousses ne poussent que là où l’air se respire. Une serre, c’est de la terre labourée sous verre dans une pièce remplie, avec une lanterne pour la lumière : les cultures y poussent comme au sol.
- **Dormir.** Un lit ne sert que là où l’air se respire.
- **Réapparaître.** Utilisez une [[RespawnBeacon|balise de réapparition]] et vous revenez dessus à votre mort, à toute heure et partout. Votre bouteille est pleine au retour. Cassez-la et vous revenez au point d’apparition.

## Les fusées

Une fusée est un [[guide:vehicles|véhicule]] qui quitte le sol. Dans la Voûte, l’air cesse de porter les ailes, les hélices, les ballons et les propulseurs ; dans le Vide, seules les tuyères poussent.

- La [[RocketNozzle|tuyère]] pousse à l’opposé de sa bouche, deux fois plus fort qu’un propulseur, dans l’air comme dans le Vide. Elle brûle de l’[[Ergol|ergol]].
- Les [[ErgolTank|réservoirs d’ergol]] le contiennent : clic droit avec de l’ergol pour le verser. L’ergol pèse : une fusée pleine est plus lourde qu’une vide, et une trop lourde ne quitte pas son pas de tir.
- L’ergol se distille au [[Still|distillateur]], qui marche comme un four : charbon, charbon de bois ou quatre varechs donnent un ergol.
- Le [[VehicleCockpit|cockpit]] est un poste de pilotage sous verre : son pilote respire, la bouteille du scaphandre se remplit, et la ligne au-dessus de la barre d’objets ajoute la montée, le poids ressenti en g et l’ergol restant.
- Le [[LandingGear|train magnétique]] tient le vaisseau là où il se pose : posez-vous doucement, lâchez les commandes, et au bout d’une demi-seconde il s’accroche avec un claquement, au sol, sur la Pâle ou sur un rocher. Toute poussée le libère.
- Le [[VehicleParachute|parachute]] s’ouvre tout seul quand le vaisseau tombe vite dans l’air, et le freine. Il ne sert à rien dans le Vide.
- Aucun véhicule ne dépasse 60 blocs par seconde.

Posée contre un sol, une pièce regarde vers le haut ; contre un plafond, vers le bas : les tuyères se mettent sous la fusée, bouche en bas.

## Le Moineau

Le Moineau est une première fusée qui vole. En créatif, */vehicle spawn sparrow* en lance un plein d’ergol. Pour le construire, de bas en haut :

1. Quatre tuyères, bouche en bas, en croix, avec un train magnétique aux quatre coins.
2. Dessus, un cœur de véhicule au milieu, quatre réservoirs d’ergol autour et des blocs de fer aux coins.
3. Une couche de fer avec un gyroscope au milieu, qui la tient droite.
4. En haut, le cockpit, deux parachutes à ses côtés et du verre devant et derrière.

Remplissez les réservoirs, asseyez-vous dans le cockpit, levez l’ancre et tenez Saut pour monter. Un Moineau plein atteint le Vide avec de l’ergol de reste : lâchez Saut et dérivez, mettez le cap sur la Pâle, et posez-vous doucement sur le train.

## Bon à savoir

- La règle de monde *vacuum* coupe tout cela : l’air se respire partout, et un lit marche n’importe où. Les bâtisseurs en créatif et les mini-jeux s’en servent.
- Les pièces ne sont surveillées que là-haut, où l’air libre ne se respire pas : au sol, toute pièce a de l’air.
