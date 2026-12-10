# Véhicules

Bateaux, voitures, avions et dirigeables se construisent bloc par bloc, puis la physique les anime : un véhicule flotte sur l’eau que sa coque déplace, roule sur ses roues, vole sur ses ailes. N’importe quel bloc peut en faire partie ; quelques pièces le font avancer.

## En construire un

1. Pose un [[VehicleCore|cœur de véhicule]] là où tu veux commencer : il quitte la grille du monde et devient un véhicule d’un bloc, ancré, pour ne pas tomber pendant que tu construis.
2. Pose des blocs contre lui, puis contre ces blocs : ils appartiennent au véhicule, pas au monde. Ils se cassent comme n’importe quel bloc.
3. Place une barre là où le pilote s’assoit : elle regarde vers l’avant du véhicule.
4. Utilise le cœur (bouton droit) la main vide, ou avec un outil, pour lever l’ancre : le véhicule tombe, flotte ou roule. Utilise-le encore pour jeter l’ancre là où il est. Tu entends la chaîne, et une ligne au-dessus de la barre d’objets dit laquelle des deux. Avec un bloc en main, le bouton droit le pose contre le cœur, comme contre n’importe quel bloc.

Chaque pièce se fabrique : le navigateur d’objets montre comment. En Créatif, */vehicle spawn* lance un véhicule tout prêt devant toi : *raft*, *motorboat*, *buggy*, *biplane* ou *airship*. */vehicle save <nom>* garde le véhicule le plus proche comme plan, que */vehicle spawn <nom>* relance.

## Les pièces

| Pièce | Ce qu’elle fait |
|---|---|
| Barre | Le siège du pilote ; l’avant du véhicule est là où elle regarde |
| Moteur | Donne sa puissance aux hélices et aux roues ; plus de moteurs, plus de puissance. Brûle du carburant |
| Hélice | Pousse dans son sens, dans l’air, et quatre fois plus fort dans l’eau ; il lui faut un moteur |
| Roue | Roule au sol, son axe dans son sens ; celles de l’avant tournent. Mets-les aux coins de la couche du bas : elles tiennent la coque un peu au-dessus du sol |
| Aile | Une plaque qui porte et stabilise quand l’air ou l’eau la traverse |
| Volet | Une aile que le pilote braque : gouverne de profondeur, aileron ou gouvernail selon sa place |
| Ballon | Porte dans l’air et tient l’altitude du véhicule |
| Propulseur | Pousse fort dans son sens, sans moteur ; brûle deux fois plus vite |
| Gyroscope | Garde le véhicule droit et le fait pivoter |

Quand tu tiens une pièce, le véhicule le plus proche montre comment il va bouger : son centre de masse (or), son avant (blanc), le sens de poussée de chaque hélice (vert) et de chaque propulseur (orange), la portance de chaque aile (bleu) et chaque roue.

## Le carburant

Les moteurs et les propulseurs brûlent ce que brûle un fourneau : [[Coal|charbon]], [[Charcoal|charbon de bois]], planches, bâtons, un seau de lave. Utilise un combustible sur un moteur ou un propulseur (bouton droit) pour en verser un dans le réservoir du véhicule, qui tient vingt charbons ; accroupi, tu poses un bloc contre lui à la place. Un moteur à pleine puissance brûle un charbon en 80 secondes, comme un fourneau ; au ralenti ou à l’ancre, un véhicule ne brûle rien. À sec, ses moteurs et ses propulseurs s’arrêtent ; les ballons, les ailes et les gyroscopes n’en ont pas besoin. Un véhicule lancé par */vehicle spawn* part le plein fait, et un véhicule piloté en Créatif ne brûle rien.

## Flotter

Chaque bloc pèse le poids de sa matière : les planches flottent, la pierre et le fer coulent. L’air enfermé par la coque compte aussi : une cale fermée de tous côtés et ouverte seulement par le haut fait flotter une coque lourde, jusqu’à ce qu’un trou dans son fond ou ses flancs laisse entrer l’eau.

## Piloter

Assieds-toi à la barre avec le bouton droit, et lève-toi avec S’accroupir.

| Touche | À la barre |
|---|---|
| Avancer, Reculer | Les gaz, en avant ou en arrière (moins vite) |
| Gauche, Droite | Tourner |
| Sauter | Monter : s’élever sur des ballons, cabrer sur des ailes ; sur une voiture, qui n’a rien pour monter, le frein |
| Sprint | Descendre, piquer |

Pendant que tu pilotes, une ligne au-dessus de la barre d’action donne la vitesse, l’altitude et le carburant qui reste. À la troisième personne, la caméra suit tout le véhicule.

Une voiture que ses roues ne portent pas, deux d’un même côté ou une à chaque bout, repose sur sa coque : la coque frotte le sol et la voiture avance à peine. La ligne au-dessus de la barre d’action le dit ; mets des roues à ses quatre coins.

Une aile posée à plat porte comme si elle était un peu cabrée : un avion construit à plat décolle dès qu’il va assez vite. Cabre pour monter plus tôt.

## À bord

Marche sur un pont en mouvement comme sur la terre ferme : tu vas avec lui, il tourne sous tes pieds et ta vue tourne avec lui. Descends par le bord, ou laisse-le trop pencher, et te voilà de nouveau dans le monde, avec la vitesse qu’il avait.

## Les chocs

Un choc violent arrache les blocs qu’il touche, les plus tendres d’abord : le verre et la laine avant le bois, le bois et la pierre avant le fer ; ils tombent en objets, sauf dans un monde en Créatif. Un atterrissage ne casse rien. Un véhicule coupé en deux continue en deux véhicules, chacun avec la vitesse qu’il avait.

Un véhicule écarte qui se trouve sur son chemin ; à plus de 6 blocs par seconde, il le blesse aussi, d’autant plus qu’il va vite.

## Bon à savoir

- Un véhicule s’arrête là où le monde n’est pas chargé autour de lui, et attend.
- Un véhicule est sauvegardé avec le monde, à sa place.
