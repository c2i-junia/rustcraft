module: rustcraft:magic
# Sorcellerie

Un [[WizardStaff|bâton de sorcier]] lance des sorts à partir de huit glyphes. Il en tient toujours un prêt, que le bouton droit lance ; maintenu un instant, le sort est grandiose. La roue des sorts choisit le glyphe prêt. Tout sort dépense de l’éther.

## Le bâton et l’éther

{{recipe WizardStaff}}

- L’éther est montré par des losanges turquoise au-dessus des cœurs. Tu en as 100 ; avec le [[EmberSceptre|sceptre de braise]], 150.
- Il revient tout seul, 9 par seconde, une fois que tu t’es reposé 1,2 seconde depuis le dernier sort.
- Le bouton gauche lance une étincelle pour 3 d’éther, et se répète tant qu’il est maintenu.
- Le sceptre se fabrique avec un bâton, une [[MotherEmber|braise mère]] et des lingots d’or.

{{recipe EmberSceptre}}

## Lancer un sort

- Le glyphe prêt est montré sous le réticule. Un bâton commence avec le Feu.
- Enfonce le bouton droit : le bâton lance le glyphe prêt là où pointe le réticule. La vue suit la souris tout du long.
- Garde le bouton enfoncé pour un sort grandiose : un cercle au sol montre où le sort tombera, et au bout de 0,75 seconde la charge est pleine et dorée. Relâché aussitôt, dans cet instant doré, il est un peu plus fort.
- Un clic gauche pendant la charge annule le sort.

## La roue des sorts

La touche est R par défaut ; change-la dans les réglages, sous Contrôles, « Roue des sorts ».

- **R maintenu** : la roue des huit glyphes s’ouvre autour du réticule. La vue reste immobile tant qu’elle est ouverte, mais tu continues de te déplacer. Pousse la souris vers un glyphe, hors du centre, ou tourne la molette (elle saute les glyphes que tu ne connais pas), puis relâche R : ce glyphe est prêt. Relâché au centre, rien ne change ; un clic droit ferme la roue sans rien changer.
- La plaque au milieu de la roue décrit le glyphe éclairé : son nom, son éther, et son sort grandiose (en or) avec l’éther qu’il coûte, en rouge quand il t’en manque. Le glyphe prêt porte des coins dorés, et celui qu’un R bref rappellerait un petit carré en dessous.
- **R bref** : revient au glyphe prêt précédent, pour alterner entre deux sorts. Sous le réticule, le glyphe prêt s’affiche dans une petite case, avec à côté celui qu’un R bref rappelle ; pendant la charge, un cadre se remplit autour de la case et devient doré quand le sort est grandiose.
- **R et 1 à 8** : tant que R est maintenu, un chiffre choisit aussitôt son glyphe.
- Ouvrir la roue ne lance jamais de sort et annule une charge en cours.
- Un glyphe que tu ne connais pas encore porte un cadenas sur la roue : il est refusé, et le jeu te le dit.

## Les huit glyphes

| Glyphe | Roue (touche) | Sort | Sort grandiose | Éther | Comment l’apprendre |
|---|---|---|---|---|---|
| Ascendant | En haut (1) | Une colonne de vent ascendant pendant 3,2 secondes, haute de 8 blocs, sous tes pieds si tu vises près de toi, sinon là où tu vises ; les créatures qui s’y trouvent montent aussi | Grand Ascendant : 18 blocs, 5,2 secondes | 10 / 28 | [[LiftTablet|Tablette de l’Ascendant]], du [[mob:Dunecaller]] |
| Feu | En haut à droite (2) | Trait de feu : un trait qui éclate, brise les blocs et allume des feux | Météore : appelé du ciel, il tombe 3,4 secondes plus tard dans un immense cratère de magma | 14 / 48 | Tout bâton le connaît |
| Bourrasque | À droite (3) | Un cône de vent qui projette au loin créatures et joueurs | Rafale : plus loin et plus fort, elle arrache feuilles et plantes | 8 / 26 | Tout bâton la connaît |
| Floraison | En bas à droite (4) | Une graine qui verdit le sol, fait pousser fleurs et pousses d’arbre, éteint les feux, fait fondre la neige et soigne les joueurs autour | Grande Floraison : fait pousser des arbres et soigne davantage | 12 / 40 | [[BloomTablet|Tablette de la Floraison]], du [[mob:Thornwarden]] |
| Orage | En bas (5) | Un éclair là où tu vises | Tempête : six éclairs autour, puis le plus grand au centre | 18 / 58 | [[StormTablet|Tablette de l’Orage]], du [[mob:IronCastellan]], ou en gardant le bâton levé (bouton droit ; un clic gauche annule la charge tout en le gardant levé) 4 secondes sous un orage |
| Givre | En bas à gauche (6) | Une lance de glace : là où elle tombe, l’eau gèle, la lave et le feu virent à l’obsidienne, des pics de givre se dressent et les créatures se figent sur place | Grand Givre : une large vague | 14 / 40 | [[FrostTablet|Tablette du Givre]], de l’[[mob:Tidecaller]] |
| Pas de l’ombre | À gauche (7) | Te téléporte vers le point visé, jusqu’à 18 blocs | Vague d’ombre : 34 blocs, et un souffle qui projette les créatures là où tu arrives | 10 / 24 | [[BlinkTablet|Tablette du Pas de l’ombre]], du [[mob:HollowKing]] |
| Mur (Rempart) | En haut à gauche (8) | Dresse un mur de pierre conjurée en travers de ta visée, couronné de runes, qui projette en l’air qui s’y trouve ; dure 25 secondes | Grand Rempart : 13 colonnes, 6 de haut, 40 secondes | 14 / 38 | [[WallTablet|Tablette du Rempart]], de la [[mob:ObsidianSentinel]] |

Les coûts en éther sont donnés normal / grandiose.

## Les tablettes

Une tablette est laissée par un gardien. Clic droit avec elle en main pour apprendre son glyphe pour de bon : la tablette est consommée, le glyphe reste à toi, et sa place s’allume sur la roue.

## Les rituels

Huit [[RuneStone|pierres runiques]] (2 avec trois [[Cobblestone|pierres]] et un [[CrystalShard|éclat de cristal]]) font un cercle : une à chaque coin et au milieu de chaque côté d’un carré de 9 blocs de large, à la hauteur de tes pieds ou un bloc au-dessus ou en dessous. Tiens-toi en son milieu, le bâton en main : la roue des sorts devient dorée et montre chaque rituel sur son glyphe. Quatre glyphes lancent leur rituel au lieu de leur sort, pour 80 d’éther.

| Glyphe | Rituel |
|---|---|
| Orage | Un orage gronde sur le monde |
| Floraison | Le jour se lève et le ciel se dégage |
| Ascendant | Un phare d’éther s’élève du cercle, haut de 72 blocs, pour une minute et demie : entre dedans et il t’emporte |
| Pas de l’ombre | Tu es ramené chez toi : à ton lit, ou au point d’apparition |

Les autres glyphes lancent leur sort comme partout ailleurs.

## Bon à savoir

- En Créatif, tous les glyphes sont connus et l’éther est gratuit.
- Les sorts ne blessent les joueurs que là où le combat est permis.
- Une créature gelée ne peut plus bouger ; une créature en feu subit des dégâts jusqu’à ce qu’elle atteigne l’eau.
- Les autres voient le glyphe flamboyer devant toi quand tu lances un sort, et l’entendent.
- La pierre conjurée, la couronne runique, la glace de givre et les pics de givre sont faits par des sorts et ne s’obtiennent pas.
