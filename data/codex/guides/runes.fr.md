# Runes

Les runes d’éther sont des tablettes de pierre gravées d’un glyphe lumineux. Tiens-en une et appuie sur le bouton d’utilisation pour lancer son sort de passage : un pas à travers l’air, une colonne de lumière qui te soulève, ou un pont de lumière au-dessus du vide. Une rune est un outil : chaque sort l’use d’un point, et elle se repose un moment avant de resservir.

## Éclats d’éther

Chaque rune, et le [[LightTether|lien de lumière]], se fabrique avec des [[EtherShard|éclats d’éther]] : quatre [[CrystalShard|éclats de cristal]] autour d’une [[Feather|plume]] en donnent deux. Les éclats de cristal viennent du [[Glowcrystal|cristal lumineux]], dans les grottes de cristal.

{{recipe EtherShard}}

## Les trois runes

| Rune | Ce qu’elle fait | Repos | Sorts |
|---|---|---|---|
| [[EtherStepRune|Pas d’éther]] | Te fait faire un pas de 5 blocs là où tu regardes, en un éclair | 1,2 s | 160 |
| [[RisingColumnRune|Colonne ascendante]] | Dresse une colonne de lumière à tes pieds pendant 6 secondes | 10 s | 48 |
| [[EtherBridgeRune|Pont d’éther]] | Pose des dalles de lumière sous tes pieds au-dessus du vide pendant 5 secondes | 8 s | 48 |

### Rune du Pas d’éther

{{recipe EtherStepRune}}

- Tu fais un pas de 5 blocs là où tu regardes, vers le haut et le bas aussi, et gardes ta vitesse : un pas en pleine chute continue de tomber, un pas en pleine course continue de courir.
- Il s’arrête avant un mur, et ne traverse jamais un portail. Contre un mur, il n’est pas lancé et la rune ne se repose pas.
- Garde le bouton enfoncé et il n’est lancé qu’une fois : appuie de nouveau pour le pas suivant.
- Un pas vers le bas compte dans la hauteur de ta chute ; un pas vers le haut n’en retire rien.

### Rune de la Colonne ascendante

{{recipe RisingColumnRune}}

- La colonne se dresse là où tu l’as lancée, de 2 blocs de rayon et 20 de haut, pendant 6 secondes, et s’efface vers son sommet.
- En marchant dedans, elle te soulève à 6 blocs par seconde environ. Accroupis-toi pour redescendre doucement. Une chute n’y fait jamais mal.
- En vol plané, elle te porte comme un courant chaud et rend leurs battements à tes ailes.
- Tout le monde peut monter dans ta colonne, pas seulement toi.

### Rune du Pont d’éther

{{recipe EtherBridgeRune}}

- Pendant 5 secondes, partout où tu marches au-dessus du vide, une dalle de lumière se pose sous tes pieds, à la hauteur d’où tu as lancé le pont : avance au-dessus d’un ravin et il te porte.
- Chaque dalle s’efface 3 secondes après que tu l’as quittée. Reste dessus et elle reste.
- Un saut retombe sur le pont ; une dalle ne se pose jamais dans un bloc, seulement dans l’air.
- Les dalles ne se minent ni ne se ramassent, et aucune sauvegarde ne les garde.

## Le lien de lumière

{{recipe LightTether}}

Le [[ChainGrapple|grappin à chaîne]] refait en lumière. Il se lance et se tient de même (voir [[guide:controls|les commandes]]), mais son rayon s’accroche jusqu’à **28 blocs**, contre 18 pour la chaîne, et Avancer te hisse à 14 blocs par seconde, contre 8.

## Bon à savoir

- La colonne et le pont se dressent selon le haut du monde : sous l’attraction d’un [[GravityCrystal|cristal de gravité]], ils ne sont pas lancés, et la rune ne se repose pas. Le pas d’éther marche quelle que soit l’attraction.
- Aucune rune n’est lancée pendant que tu voles en créatif.
- Les serveurs et les jeux du réseau officiel peuvent couper les runes : la règle *blinking* de */gamerule*, dans les [[guide:commands|commandes]]. Une colonne ou un pont déjà lancé va jusqu’au bout.
