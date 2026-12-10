module: rustcraft:disasters
# Catastrophes naturelles

Trois catastrophes peuvent frapper le monde : une tornade, une éruption volcanique et un raz-de-marée. Elles détruisent vraiment le terrain, et ce qu'elles laissent reste : une cicatrice d'arbres arrachés, une nouvelle montagne, une plage de sable loin dans les terres. Pour l'instant, seul un opérateur les déclenche, avec */disaster*.

## En déclencher une

- */disaster tornado*, */disaster eruption*, */disaster tsunami* : en déclenche une devant vous. Une tornade se forme à environ 140 blocs, un volcan à environ 120.
- *[puissance]* : de 1 à 5, 3 par défaut. La puissance d'une tornade est son échelle, EF1 à EF5.
- *[distance]* : à combien de blocs devant vous.
- *[secondes]* : la fait commencer autant de secondes après son début, pour voir tout de suite un moment plus tardif.
- */disaster list* : celles qui sévissent, où elles en sont et à quelle distance.
- */disaster stop* : les apaise toutes d'un coup. La lave refroidit, la mer revient à son niveau, et ce qui a été détruit le reste.

Trois au plus sévissent à la fois. Une barre en haut de l'écran nomme la plus proche. Un monde sans le module des catastrophes refuse la commande.

## Chacune en cinq actes

Chaque catastrophe passe par un présage, une montée, un paroxysme, un déclin et une cicatrice, ce qu'elle laisse. Le ciel s'assombrit au-dessus d'elle, le sol tremble près d'elle, et on l'entend venir de loin.

## La tornade

- Le présage : les nuages descendent et tournent au-dessus de l'endroit où elle va se former.
- Elle touche le sol et revient vers l'endroit d'où vous l'avez appelée, en passant à côté de vous.
- Le vent arrache ce qu'il atteint, le plus fragile d'abord : les feuilles, les plantes et le verre, puis le bois et la terre. En EF4 et EF5, il arrache aussi la pierre. Il racle l'herbe du sol sur son passage.
- Ce qu'il arrache tourne autour de l'entonnoir et retombe plus loin, en tas de blocs.
- Elle attire les joueurs et les créatures vers son cœur et les projette en l'air. Restez hors de sa route.

## L'éruption

- Le présage : le sol gronde et des fissures de magma rougeoient là où le volcan va surgir.
- Une explosion ouvre la cheminée et projette des blocs, puis la montagne enfle, de basalte et de [[Cinder|scorie]], un cratère à son sommet.
- Au paroxysme, une colonne de cendres s'élève, la foudre frappe en son sein, des bombes de magma pleuvent alentour et des coulées de lave dévalent les pentes. La lave qui atteint l'eau devient de l'obsidienne.
- Des nuées ardentes dévalent le cône : elles brûlent les feuilles, calcinent les bûches en [[CharredLog|bûches calcinées]], enflamment ce qui brûle et brûlent ceux qu'elles atteignent.
- La [[VolcanicAsh|cendre volcanique]] tombe sur les terres alentour et s'y dépose.
- Dans sa cicatrice, la lave se fige en basalte. La nouvelle montagne reste.

## Le raz-de-marée

- Il lui faut la pleine mer : au moins 6 blocs de fond sur 32 blocs, à moins de 300 blocs. Il la cherche d'abord devant vous, puis tout autour. Sans pleine mer, il est refusé.
- Le présage : la mer se retire. Le fond marin est à nu, épaves et bateaux posés sur le sable.
- Puis la vague déferle sur la côte. Elle remonte les vallées, contourne les collines et brise ce qu'elle atteint : plus l'eau est rapide et profonde, plus elle détruit. Le bois part à la dérive avec elle.
- Dans la vague, on nage et on peut se noyer, et le courant vous emporte.
- Le reflux ramène l'eau vers la mer. Dans sa cicatrice, le sable couvre le sol qu'il a inondé, et l'eau reste dans les creux assez profonds pour la garder.

## Ce qu'elles épargnent

- La bedrock et les blocs qu'aucune explosion ne brise.
- Tout, quand la règle *blast_breaking* est désactivée : les catastrophes ne brisent alors rien, même si le volcan grandit toujours.
- Les coffres et autres conteneurs qu'elles brisent lâchent ce qu'ils contenaient.
