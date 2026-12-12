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
- Le [[ManeuveringThruster|propulseur de manœuvre]] est une petite tuyère, quatre fois moins forte : sur les côtés d’un vaisseau, il le pousse de côté, en haut, en bas ou en arrière.
- Les [[ErgolTank|réservoirs d’ergol]] le contiennent : clic droit avec de l’ergol pour le verser. L’ergol pèse : une fusée pleine est plus lourde qu’une vide, et une trop lourde ne quitte pas son pas de tir.
- L’ergol se distille au [[Still|distillateur]], qui marche comme un four : charbon, charbon de bois ou quatre varechs donnent un ergol.
- Le [[VehicleCockpit|cockpit]] est un poste de pilotage sous verre : son pilote respire, la bouteille du scaphandre se remplit et ses instruments disent la montée, le poids ressenti en g et l’ergol restant.
- Le [[LandingGear|train magnétique]] tient le vaisseau là où il se pose : posez-vous doucement, lâchez les commandes, et au bout d’une demi-seconde il s’accroche avec un claquement, au sol, sur la Pâle ou sur un rocher. Toute poussée le libère.
- Le [[VehicleParachute|parachute]] s’ouvre tout seul quand le vaisseau tombe vite dans l’air, et le freine. Il ne sert à rien dans le Vide.
- Aucun véhicule ne dépasse 60 blocs par seconde dans le monde, près du sol d’une planète et parmi les astéroïdes, ni 120 en plein espace. À pleine vitesse, ses tuyères ne brûlent que de quoi porter son poids.

Posée contre un sol, une pièce regarde vers le haut ; contre un plafond, vers le bas : les tuyères se mettent sous la fusée, bouche en bas.

## Voler dans l’espace

Là où le monde ne pèse presque plus, le poste de pilotage d’un vaisseau doté d’un [[VehicleGyroscope|gyroscope]] se conduit autrement. Les touches du vaisseau sont dans les réglages des commandes.

- **La souris tourne le vaisseau** : vous regardez où va son nez, et il suit. Deux touches le font rouler. Tenez la touche du regard libre pour regarder autour de vous sans le tourner.
- **Les touches de déplacement le poussent** : en avant, en arrière et de côté ; Saut le pousse vers le haut, Courir vers le bas. Rien ne ralentit un vaisseau dans le Vide : il continue quand vous lâchez tout.
- **Les amortisseurs** freinent pour vous : là où vous ne demandez rien, les tuyères arrêtent le vaisseau. Coupez-les pour dériver sans brûler d’ergol.
- **Le verrouillage** prend le corps le plus proche du milieu de la vue : la Terre, une planète ou un autre vaisseau. Les amortisseurs suivent alors sa course : lâchez tout, et vous restez immobile à côté de lui. La même touche le libère.
- **Les instruments**, en bas à droite, montrent votre vaisseau et la force de ses tuyères dans chaque sens, sa vitesse par rapport à sa référence, sa distance et son ergol. Dans la vue, l’anneau vert est là où vous allez, le rouge là d’où vous venez.
- Un vaisseau ne va que dans les sens où ses tuyères le poussent. Donnez-lui-en de chaque côté ; le gyroscope le tient droit, même quand elles ne sont pas en son milieu.

## Le Moineau

Le Moineau est une première fusée qui vole dans tous les sens. En créatif, */vehicle spawn sparrow* en lance un plein d’ergol, le meilleur modèle pour construire le vôtre :

1. Six tuyères, bouche en bas, autour du milieu, avec un train magnétique aux quatre coins.
2. Dessus, le cœur de véhicule, une nacelle de trois réservoirs d’ergol de chaque côté et deux gyroscopes, qui le tiennent droit.
3. Au bout des nacelles, deux tuyères qui le poussent en avant et deux qui le freinent.
4. Des propulseurs de manœuvre sur les deux côtés et sur le dessus, pour aller de côté et descendre.
5. Au nez, le cockpit derrière son verre, et des marches à la poupe pour y monter.

Remplissez les réservoirs, asseyez-vous dans le cockpit, levez l’ancre et tenez Saut pour monter. Dans l’espace, verrouillez la Pâle, poussez en avant, freinez à temps, et posez-vous doucement sur le train.

## Bon à savoir

- La règle de monde *vacuum* coupe tout cela : l’air se respire partout, et un lit marche n’importe où. Les bâtisseurs en créatif et les mini-jeux s’en servent.
- Les pièces ne sont surveillées que là-haut, où l’air libre ne se respire pas : au sol, toute pièce a de l’air.
