# Le mode Architecte

Le mode Architecte façonne le monde à grands traits : un sol, un mur, un pavé de pierre, un dôme de verre, un trou dans une colline, un bâtiment copié et reposé plus loin. Il est réservé aux **opérateurs** en mode **Créatif** : en solo, c’est vous. Appuyez sur **Tab** pour l’activer et le désactiver ; un panneau en haut à gauche montre ses réglages et ses touches.

Tant qu’il est actif, les boutons de la souris dessinent au lieu de casser et de poser, et ils portent loin : environ 128 blocs.

## Dessiner une zone

- **Deux clics droits** construisent. Le premier clic part de la face visée ; déplacez la visée et la zone s’étend sur le plan de cette face, en vert ; le second clic la pose, avec le bloc que vous tenez en main.
- **Deux clics gauches** creusent, en rouge : les blocs de la zone deviennent de l’air.
- **Alt et deux clics** sélectionnent, en bleu, sans rien changer.
- Entre les deux clics, la **molette** épaissit la zone : vers le haut, elle élève une construction ou approfondit un creusement ; vers le bas, l’inverse. Avec **Ctrl**, elle avance de 8 blocs par cran.
- L’autre bouton abandonne le dessin.

Sous le réticule, la taille de la zone et son nombre de blocs s’affichent pendant le dessin. Une édition compte au plus 2 097 152 blocs : une zone plus grande s’affiche en rouge et est refusée.

## La sélection

La dernière zone dessinée est la sélection, tracée en bleu. Visez l’un de ses côtés et tournez la molette : ce côté est poussé ou tiré, et une croix le marque. Ensuite, avec **Alt** et une lettre :

- **Alt+F** la remplit du bloc en main, **Alt+D** (ou **Suppr**) la vide.
- **Alt+R** remplace, dans la sélection, chaque bloc semblable à celui que vous visez par le bloc en main, ou par de l’air si votre main est vide.
- **Alt+C** la copie, **Alt+X** la coupe, **Alt+V** colle : la copie suit votre visée en orange, la molette la tourne d’un quart de tour, un clic droit la pose, autant de fois que vous voulez, et un clic gauche termine le collage.
- **Alt+E** l’empile : des copies s’alignent dans la direction où vous regardez, la molette les compte (jusqu’à 64) et un clic droit les pose. Un mur prolongé, une tour plus haute, une rangée de piliers.
- **Alt+Q** oublie la sélection.

Les lettres sont celles qu’imprime votre clavier : sur un clavier AZERTY, **Alt+Z** est la touche marquée Z.

## Formes, remplissages et masques

- **Alt+S** change la forme dessinée dans la zone : un pavé, un cylindre debout ou une sphère. Le dessin montre ses anneaux.
- **Alt+H** change le remplissage : plein, creux (une coque d’un bloc d’épaisseur), murs (sans sol ni plafond) ou arêtes (un cadre).
- **Alt+M** change le masque : partout, dans l’air seulement (ce qui est là reste), ou sur les blocs seulement (l’air reste de l’air : une colline rhabillée d’une autre pierre).
- **Alt+B** mélange au hasard tous les blocs de votre barre, pour un sol de pierre et de gravier ou un mur de briques usées.
- **Alt+A** choisit si un collage pose aussi son air, vidant ce qu’il recouvre (une copie exacte, par défaut), ou laisse ce qui est là.

Creuser et vider suivent la forme mais en vident toujours tout l’intérieur.

## Annuler et rétablir

**Alt+Z** annule votre dernière édition, **Alt+Y** la refait. Le serveur garde vos 32 dernières éditions tant que vous restez dans le monde ; chaque opérateur n’annule que les siennes. Une grande édition se pose en quelques secondes : le panneau montre son avancement, et vos ordres suivants l’attendent.

## Dans le chat

- */fill <x1> <y1> <z1> <x2> <y2> <z2> <bloc> [remplissage] [forme]* remplit la zone entre deux coins : *~* désigne votre position, *~3* trois blocs plus loin. *air* la vide. Exemple : */fill ~ ~-1 ~ ~10 ~-1 ~10 stone*. Les mots du remplissage et de la forme sont en anglais : *solid*, *hollow*, *walls*, *outline* ; *cuboid*, *cylinder*, *sphere*.
- */undo* et */redo* annulent et refont, comme **Alt+Z** et **Alt+Y**.

Voir [[guide:commands|les commandes]] pour les autres.
