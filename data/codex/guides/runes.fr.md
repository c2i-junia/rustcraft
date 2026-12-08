module: rustcraft:magic
# Runes

Les runes d’éther sont des tablettes de pierre gravées d’un glyphe lumineux. Portes-en une dans l’emplacement d’accessoire actif de l’inventaire et appuie sur la touche d’accessoire (V) pour lancer son sort de passage : un pas à travers l’air, une colonne de lumière qui te soulève, ou un pont de lumière au-dessus du vide. Une rune tenue en main ne fait rien : le bouton droit la range dans l’emplacement actif, s’il est libre. Une rune est un accessoire : elle ne s’use jamais, et se repose un moment avant de resservir, ce que montre son emplacement à côté de la barre d’objets.

## Éclats d’éther

Chaque rune, et le [[LightTether|lien de lumière]], se fabrique avec des [[EtherShard|éclats d’éther]] : quatre [[CrystalShard|éclats de cristal]] autour d’une [[Feather|plume]] en donnent deux. Les éclats de cristal viennent du [[Glowcrystal|cristal lumineux]], dans les grottes de cristal.

{{recipe EtherShard}}

## Les trois runes

| Rune | Ce qu’elle fait | Repos |
|---|---|---|
| [[EtherStepRune|Pas d’éther]] | Te fait faire un pas de 5 blocs là où tu regardes, en un éclair | 1,2 s |
| [[RisingColumnRune|Colonne ascendante]] | Dresse une colonne de lumière à tes pieds pendant 6 secondes | 10 s |
| [[EtherBridgeRune|Pont d’éther]] | Pose des dalles de lumière sous tes pieds au-dessus du vide pendant 5 secondes | 8 s |

### Rune du Pas d’éther

{{recipe EtherStepRune}}

- Tu fais un pas de 5 blocs là où tu regardes, vers le haut et le bas aussi, et gardes ta vitesse : un pas en pleine chute continue de tomber, un pas en pleine course continue de courir.
- Il s’arrête avant un mur, et ne traverse jamais un portail. Contre un mur, il n’est pas lancé et la rune ne se repose pas.
- Garde la touche enfoncée et il n’est lancé qu’une fois : appuie de nouveau pour le pas suivant.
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

Le [[ChainGrapple|grappin à chaîne]] refait en lumière. Il se porte dans l’emplacement actif, se lance et s’utilise de même, avec la touche d’accessoire (voir [[guide:controls|les commandes]]), selon les mêmes règles, mais son rayon s’accroche jusqu’à **28 blocs**, contre 18 pour la chaîne. Il hisse aussi vite que la chaîne.

## Bon à savoir

- La colonne et le pont se dressent selon le haut du monde : sous l’attraction d’un [[GravityCrystal|cristal de gravité]], ils ne sont pas lancés, et la rune ne se repose pas. Le pas d’éther marche quelle que soit l’attraction.
- Aucune rune n’est lancée pendant que tu voles en créatif.
- Les serveurs et les jeux du réseau officiel peuvent couper les runes : la règle *blinking* de */gamerule*, dans les [[guide:commands|commandes]]. Une colonne ou un pont déjà lancé va jusqu’au bout.
