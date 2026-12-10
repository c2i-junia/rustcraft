# Les géants

Trois familles de créatures bien plus grandes que toutes les autres, de 8 à 128 blocs : le [[mob:Titan]], le [[mob:EmberWyrm]] et le [[mob:Behemoth]]. Chacune existe à toutes les tailles, la même créature mise à l’échelle, pour que tu voies quelle taille rend le mieux. Un géant change le pays qu’il traverse : les pieds d’un titan écrasent la forêt, le souffle d’un wyrm l’embrase, la charge d’un béhémoth y ouvre une route. Pour l’instant, ils ne viennent jamais d’eux-mêmes : quelqu’un les fait venir.

## En faire venir un

- */giant titan*, */giant wyrm* ou */giant behemoth*, suivi d’une taille en blocs si tu en veux une, fait venir un géant à une taille et demie devant toi, tourné vers toi ; un wyrm arrive en l’air au-dessus de cet endroit. Sans taille, il a celle de son modèle. La taille est ramenée entre 8 et 128.
- */giant kill* abat le géant le plus proche de toi : il tombe et laisse ce qu’il laisse, comme s’il était tué.
- Sur un serveur, ce sont des commandes d’opérateur ; en solo, tu peux les lancer. Voir [[guide:commands|les commandes]].
- En créatif, chaque famille a quatre œufs d’apparition dans l’onglet Créatures, du plus petit au plus grand :

{{table giants.eggs | Géant | Œuf | Taille | Santé}}

La taille d’un titan ou d’un béhémoth est sa hauteur debout ; celle d’un wyrm, son envergure. Sa santé croît plus vite que sa taille : deux fois plus grand, il est presque trois fois plus dur à abattre.

## Senti de loin

- Un géant se voit aussi loin que le paysage, et plus loin encore selon sa taille : il se dresse au-dessus de l’horizon des tronçons que tu vois.
- Ses pas secouent ta vue, d’autant plus qu’il est grand et que tu es près. Tu les entends un instant après les avoir sentis, le son mettant du temps à venir ; sa voix porte jusqu’à huit fois sa taille.
- Pendant qu’il se bat, les joueurs proches voient sa barre : son nom, sa taille et sa santé.

## Ce qu’ils brisent

Un géant passe à travers les plantes, les feuillages et le bois, et brise le verre et ce qui casse d’un rien. Dès 24 blocs, il écrase aussi la terre (terre, sable, gravier), dès 48 la pierre, mais jamais la bedrock, l’obsidienne, ni ce qui contient quelque chose (coffres, fourneaux). Dès 40 blocs, ses empreintes s’enfoncent dans le sol. Rien de ce qu’il brise ne laisse d’objet.

La règle *giant_breaking* du monde (mode Avancé des règles du monde, ou */gamerule giant_breaking false*) garde le monde tel qu’il est : les géants ne brisent alors rien, n’embrasent rien et ne bâtissent aucun tertre, et leurs coups font toujours mal.

## Le Titan des Tertres

Neutre : il marche au loin et s’arrête pour regarder autour de lui. Il se retourne contre qui le frappe, ou reste 3 secondes à ses pieds, et rugit. Puis il choisit son coup selon ta distance :

- à ses pieds, il **piétine** : un pied levé haut, puis abattu, un cratère, et te voilà projeté en l’air ;
- un peu plus loin, il donne un **revers** du poing à hauteur de genou, qui écrase ce qu’il traverse et t’envoie au loin ;
- plus loin encore, il **lance** un rocher : il l’arrache au sol devant lui, laissant un trou, et le rocher éclate là où il tombe.

Chaque coup tarde à venir, d’autant plus que le titan est grand : guette son pied, son bras, ses mains dans le sol, et écarte-toi. Tué, il tombe en avant, couchant les arbres sous lui, et son corps devient un tertre, un long monticule de pierre, de pierre brute et de gravier couvert d’herbe, du minerai en son cœur : du fer, de l’or dès 32 blocs, des diamants dès 64.

## Le Wyrm de Braise

Hostile : il tourne haut au-dessus de l’endroit où on l’a fait venir et chasse tout joueur en survie qui s’approche. Il rugit, puis fait des **passes en rase-mottes** : il pique pour passer bas au-dessus de toi et **crache le feu** en passant, un cône qui embrase les arbres et le sol et brûle qui s’y trouve, puis remonte et vire pour la passe suivante. Le feu se propage ensuite de lui-même.

Après trois passes, il **se pose** sur une hauteur près de toi : le souffle de ses ailes te repousse, il mord si tu es à sa portée, rugit et redécolle. Au sol, c’est le moment de le frapper. Sous la moitié de sa santé, il revient plus vite. Tué, il tombe du ciel, creuse un cratère là où il s’écrase et couche les arbres là où il gît.

## Le Béhémoth de Pierre

Territorial : il broute et trotte. Il se retourne contre qui le frappe ou s’approche trop, et rugit en frappant le sol de ses sabots. Puis il **charge** droit sur l’endroit où tu étais, bien plus vite qu’il ne marche, ouvrant une route à travers tout ce que sa taille brise et projetant haut et loin qui il rencontre.

Une charge qui bute sur ce qu’il ne peut briser, ou sur une pente trop raide, l’**étourdit** quelques secondes : son point faible, où tes coups le frappent deux fois plus fort. Un petit béhémoth s’étourdit contre une butte de terre, un plus grand seulement contre la pierre ou une falaise. Tué, il tombe sur le flanc.

## Ce qu’ils laissent

Un géant tué laisse du fer, puis de l’or dès 32 blocs et des diamants dès 64, d’autant plus qu’il est grand, et beaucoup d’expérience. Les joueurs proches de lui quand il tombe comptent comme l’ayant vaincu. Un titan laisse aussi son tertre.

## Bon à savoir

- Un géant ne se bat contre personne dans un monde paisible, ni contre un joueur en créatif.
- Ses coups frappent d’autant plus fort qu’il est grand, mais aucun coup n’ôte plus de 36 points de santé avant que la difficulté compte : un joueur en armure complète en réchappe.
- Un géant ne disparaît jamais de lui-même. Quand le monde est rechargé, il a oublié son combat et repart calme.
