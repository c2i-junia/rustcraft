module: rustcraft:electricity
# Électricité

L’électricité porte l’énergie des machines qui la produisent aux machines qui s’en servent. Brûle du combustible dans une [[CombustionGenerator|génératrice à braise]], ou tire-la du soleil, du vent, de l’eau et des orages ; amène-la à tes machines par des [[PowerCable|câbles électriques]] ; garde le surplus dans des [[Battery|batteries]]. Avec elle, des [[InductionFurnace|fours à induction]] cuisent sans combustible à eux, une [[Drill|foreuse]] creuse un puits jusqu’au fond du monde, et une [[TeslaCoil|bobine Tesla]] garde ta base la nuit.

La puissance se compte en watts (W) : ce qu’une machine produit ou consomme chaque seconde. L’énergie se compte en joules (J) : ce que contient une batterie. Les grandes valeurs prennent un préfixe : 1 kW vaut 1000 W, 1 kJ vaut 1000 J. Une machine de 1 kW qui tourne une seconde consomme 1 kJ.

La plupart des machines se fabriquent avec une [[CopperCoil|bobine de cuivre]], huit fils de cuivre autour d’un lingot de fer.

{{recipe CopperCoil}}

## Les réseaux

- Les blocs électriques qui se touchent par une face sont reliés : câble à câble, câble à machine, machine à machine. Aucun sens à respecter.
- Tous les blocs reliés ensemble forment un réseau. À chaque instant, le réseau partage ce que ses producteurs produisent entre ses consommateurs.
- Le soleil, le vent et l’eau donnent d’abord, gratuitement. Les génératrices ne brûlent que pour le reste, et pour charger les batteries.
- Ce que les consommateurs n’utilisent pas charge les batteries. Quand les producteurs ne suffisent pas, les batteries comblent la différence.
- Quand même les batteries n’y suffisent pas, chaque consommateur reçoit la même part de ce qu’il demande, et travaille d’autant plus lentement : le réseau est *sous-alimenté*.
- L’énergie gratuite qu’aucun consommateur n’utilise et qu’aucune batterie ne prend est perdue : une éolienne tourne quand même.
- Un câble s’illumine tant que son réseau fait circuler de l’énergie.
- Un réseau peut être très grand, mais pas sans fin : au-delà de 32 768 blocs, plus rien n’y circule.
- Rien n’explose, ne brûle ni ne casse à cause d’une erreur de câblage.

{{recipe PowerCable}}

## Les producteurs

### La génératrice à braise

[[CombustionGenerator]] (1,5 kW) : brûle tout combustible de four. Ouvre-la (bouton droit) et mets le combustible dans sa case, ou laisse un [[Funnel|entonnoir]] sur son côté la nourrir ; un entonnoir au-dessus ne lui donne rien. Un combustible donne 20 J pour chaque tick qu’il brûlerait dans un four : un [[Coal|charbon]] contient 32 kJ, environ 21 secondes à pleine puissance. La génératrice ne brûle que pour l’énergie que son réseau utilise : un charbon cuit autant d’objets dans un four à induction que dans un four (8), seulement plus vite. Elle rougeoie et fume tant qu’elle brûle.

{{recipe CombustionGenerator}}

### Le panneau solaire

[[SolarPanel]] (150 W) : produit du courant avec la lumière du jour : toute sa puissance à midi, moins le matin et le soir, rien la nuit. La pluie divise sa production par deux, l’orage par quatre. Il lui faut le ciel ouvert : aucun bloc au-dessus, pas même du verre. Il vérifie son ciel toutes les 5 secondes. Six panneaux font tourner un four à induction à midi.

Dans le [[guide:space|Vide]], au-dessus de y 1 500, le soleil est au plus fort : un panneau qui voit le ciel donne deux fois sa puissance de midi, 300 W, de jour comme de nuit, par tous les temps.

{{recipe SolarPanel}}

### L’éolienne

[[WindTurbine]] (1,2 kW) : produit du courant avec le vent, qui forcit avec la hauteur : rien au niveau de la mer (y 62) ni plus bas, tout son souffle à 64 blocs au-dessus de la mer (y 126) et plus haut, la moitié à mi-hauteur. La météo fixe ce qu’elle en reçoit : 60 % de sa puissance par beau temps, 90 % sous la pluie, 120 % sous l’orage. De lentes rafales font varier cela de 20 % en plus ou en moins sur une demi-minute.

Son rotor tourne devant la face qui te regardait quand tu l’as posée : un disque de 3 blocs de rayon, 7 blocs de large sans ses coins, autour de la case devant cette face. Garde ce disque libre de tout bloc, et du disque d’une autre éolienne : deux éoliennes côte à côte doivent être à 7 blocs l’une de l’autre. Sinon, son rotor ne peut pas tourner : l’éolienne ne montre que son moyeu, ne produit rien et dit *Bloqué*. Elle vérifie son disque toutes les 2 secondes.

{{recipe WindTurbine}}

### La roue à aubes

[[WaterWheel]] (jusqu’à 1,28 kW) : produit du courant avec l’eau qui bouge. Son axe pointe vers l’endroit d’où tu l’as posée, et sa roue, de 3 blocs de large, se dresse en travers de cet axe : ses aubes plongent dans les 8 cases autour du bloc de la roue, dans le plan de la roue. Chaque case où coule de l’eau compte un point, chaque case où tombe de l’eau deux ; l’eau dormante, une source, ne compte rien. Un point donne 80 W : de l’eau qui tombe dans les huit cases donne 1,28 kW. Elle vérifie son eau toutes les 2 secondes.

{{recipe WaterWheel}}

### Le paratonnerre

[[LightningRod]] (500 kJ par éclair) : capte la foudre. Pendant un orage, un éclair qui devait tomber à 64 blocs ou moins d’un paratonnerre qui voit le ciel tombe sur le plus proche d’entre eux (voir [[guide:weather|la météo]]). Ses 500 kJ vont d’un coup dans les batteries du réseau du paratonnerre, bien au-delà des 2 kW qu’une batterie prend d’habitude, dans la limite de ce qu’elles peuvent contenir ; le reste est perdu. Un éclair remplit une batterie et le quart d’une autre : relie le paratonnerre à deux batteries. Le paratonnerre rougeoie pendant 5 secondes après un éclair. Un paratonnerre sous un bloc, ou qui reçoit le signal, ne capte rien.

{{recipe LightningRod}}

## Le stockage

[[Battery]] (400 kJ) : prend et rend jusqu’à 2 kW. Sa face avant montre sa charge en quatre barres. Pleine, elle fait tourner un four à induction pendant environ 8 minutes. Cassée, elle perd sa charge.

{{recipe Battery}}

## Les machines

### Le four à induction

[[InductionFurnace]] (800 W) : un four sans combustible. À pleine puissance, il cuit un objet en 5 secondes pour 4 kJ, deux fois plus vite qu’un four ; sous-alimenté, il ralentit. Sa fenêtre est celle d’un four, avec une jauge de puissance à la place du combustible. Un entonnoir au-dessus le remplit et un entonnoir en dessous le vide, comme pour un four ; un entonnoir sur son côté ne lui donne rien. Il rougeoie tant qu’il travaille.

{{recipe InductionFurnace}}

### La foreuse

[[Drill]] (2 kW) : creuse la colonne de 3 × 3 sous elle, couche par couche, jusqu’au fond du monde. Dans chaque couche, elle creuse d’abord les huit cases autour du milieu, en partant du nord dans le sens des aiguilles d’une montre, puis le milieu, où elle pose un tube de forage avant de descendre. Un bloc coûte 1 kJ, plus 1,5 kJ par point de dureté : la terre 1,75 kJ, la pierre 3,25 kJ, une seconde et demie à pleine puissance. Une couche de pierre prend environ 15 secondes.

Ce qu’elle creuse va dans le conteneur posé sur la foreuse, sinon dans un conteneur à côté : au nord, à l’est, au sud, puis à l’ouest. Sans conteneur, tout tombe sur la foreuse. Casse la foreuse et son tube part avec elle ; le tube n’a pas d’objet et ne lâche rien.

Elle ne creuse jamais une couche qu’elle ne peut pas creuser entière. Elle s’arrête, et dit pourquoi :

- quand ses conteneurs sont tous pleins : *Plein* ;
- devant de l’eau, de la lave, ou un bloc sous l’eau : *Noyé* ;
- devant un bloc que rien ne casse, comme la roche-mère ou l’obsidienne : *Bloc incassable* ;
- devant un bloc qui contient quelque chose, comme un coffre, un four ou une machine électrique : *Bute sur un contenant* ;
- devant un endroit qu’aucune explosion ne peut casser, comme la zone protégée d’un mod, un portail, ou n’importe où dans un monde où les explosions ne cassent aucun bloc : *Protégé* ;
- au fond du monde : *Au fond*.

Un opérateur peut interdire les foreuses : dans un monde dont la règle *drilling* est coupée (*/gamerule drilling false*), une foreuse ne creuse rien et ne demande aucune puissance : *Interdit par une règle*.

{{recipe Drill}}

### La bobine Tesla

[[TeslaCoil]] (2 kW) : garde une base. Elle charge une réserve de 2 kJ, qu’elle remplit en une seconde. Une fois par seconde au plus, chargée, elle frappe la créature hostile la plus proche qu’elle voit à 8 blocs ou moins de son sommet : un arc qui inflige 6 points de dégâts (3 cœurs), repousse un peu, et vide sa réserve. Elle ne frappe jamais un joueur, un villageois, une créature apprivoisée, un boss ni un gardien.

{{recipe TeslaCoil}}

## Porter le courant au loin

### Les poteaux et les lignes aériennes

Un [[PowerPole|poteau électrique]] transporte le courant comme un câble, et porte des lignes aériennes. Tiens un [[WireSpool|touret de câble]] et utilise-le sur un poteau, puis sur un autre poteau : une ligne se tend entre eux, et relie leurs réseaux comme s’ils se touchaient. Chaque ligne prend un touret.

- Les deux poteaux peuvent être jusqu’à 32 blocs l’un de l’autre, sans rien de solide sur le chemin de la ligne.
- Un poteau porte 4 lignes au plus. Deux poteaux qui se touchent sont déjà reliés.
- Utilise un touret sur deux poteaux qu’une ligne relie, et la ligne se décroche : tu récupères son touret.
- Casse un poteau, et ses lignes tombent, chacune lâchant son touret.
- Une ligne transporte le courant tant que les chunks de ses deux poteaux sont chargés.

{{recipe PowerPole}}

{{recipe WireSpool}}

### Les disjoncteurs

Un [[Breaker|disjoncteur]] transporte le courant comme un câble tant qu’il est fermé. Utilise-le (bouton droit) pour l’ouvrir ou le fermer. Un signal l’ouvre tant qu’il dure ; il se referme quand le signal s’arrête, sauf si tu l’as ouvert à la main. Tant que le signal le tient ouvert, l’utiliser ne fait que reprendre une ouverture à la main. Un disjoncteur ouvert ne relie rien : il coupe son réseau en deux, et chaque côté fonctionne seul. Places-en un entre une partie de ta base et le reste, et un levier à côté éteint cette partie.

{{recipe Breaker}}

## Le signal

L’électricité et le signal travaillent ensemble :

- Un producteur ou une machine qui reçoit le signal s’arrête : une génératrice cesse de brûler, un panneau, une éolienne ou une roue ne produit plus rien, un paratonnerre ne capte plus la foudre, un four à induction cesse de cuire, une foreuse cesse de creuser, une bobine Tesla cesse de se charger et de frapper. Un [[Lever|levier]] à côté d’une génératrice l’éteint.
- Un disjoncteur qui reçoit le signal s’ouvre.
- Une batterie ne s’arrête pas. Une [[Gauge|jauge de signal]] avec une batterie derrière elle lit sa charge, comme elle lit un coffre : 0 quand la batterie est vide, jusqu’à 15 quand elle est pleine.

## Le multimètre

Tiens un [[Multimeter|multimètre]] et vise un bloc électrique à portée : une fiche en haut à droite montre ce qu’il mesure.

- La machine : ce qu’elle est, ce qu’elle fait, la puissance qu’elle rend (+) ou prend (-), et l’énergie qu’elle contient.
- Son réseau : la puissance produite, demandée et fournie, l’énergie stockée sur ce que ses batteries peuvent contenir, la satisfaction (la part de ce qui était demandé qui a été fournie), et combien il compte de producteurs, de stockages, de consommateurs et de conducteurs.
- Un graphique des 30 dernières secondes : les barres de ce qui a été produit, et les traits de ce qui a été demandé.

{{recipe Multimeter}}

## À bord

Un [[guide:vehicles|véhicule]] a ses propres réseaux. Ses blocs électriques qui se touchent sont reliés comme dans le monde, et fonctionnent pendant qu’il navigue, roule ou vole : câbles, disjoncteurs, batteries, panneaux solaires, génératrices à braise, et les pièces ci-dessous. Les réseaux d’un véhicule ne rejoignent jamais ceux du monde, ni ceux d’un autre véhicule, même là où leurs câbles se touchent : seule une prise de bord fait passer le courant, dans un seul sens, du quai au vaisseau.

- Les éoliennes, les roues à aubes, les paratonnerres, les foreuses, les bobines Tesla, les fours à induction, les régénérateurs d’air et les bornes de quai ont besoin du monde autour d’eux : sur un véhicule, ils ne font rien et disent *Pas sur un véhicule*. Un touret de câble n’y tend aucune ligne.
- Un panneau solaire à bord a besoin du ciel au-dessus de lui, sur le véhicule et dans le monde. Il donne moins quand le véhicule penche, et rien à l’envers ; dans le Vide, deux fois sa puissance de midi, comme au sol.
- Une [[CombustionGenerator|génératrice à braise]] à bord brûle le réservoir du véhicule, le combustible de ses moteurs, et non une case à elle : utilise un combustible sur elle (bouton droit) et il va dans le réservoir, comme sur un moteur. Quand le véhicule est piloté en Créatif, elle ne brûle rien.
- Les batteries à bord gardent leur charge quand le monde est sauvegardé, et une batterie arrachée dans un choc garde la sienne.
- Un véhicule tout entier là où le monde n’est pas chargé s’arrête, ses réseaux aussi.

### Le moteur électrique

[[ElectricMotor]] (1 kW) : entraîne les hélices et les roues comme un [[VehicleEngine|moteur]], avec le courant à bord au lieu de combustible. Il tire autant que la propulsion en demande, jusqu’à 1 kW, et rien au repos ni quand le frein tient les roues ; à pleine puissance, il entraîne aussi fort qu’un moteur. À court de courant, il entraîne d’autant plus faiblement. Les moteurs à combustible et les moteurs électriques mettent leur puissance en commun : ceux à combustible donnent d’abord, les électriques le reste. Une hélice dans le Vide, où elle n’a rien sur quoi pousser, ne demande rien.

{{recipe ElectricMotor}}

### Le propulseur ionique

[[IonThruster]] (3 kW) : pousse le véhicule à l’opposé de sa tuyère avec le seul courant, trois fois moins fort qu’un [[VehicleThruster|propulseur]], sans brûler ni combustible ni ergol, et sans besoin d’air : il pousse dans le Vide comme au sol. Il tire de ses 3 kW autant que sa manette en demande ; à court de courant, il pousse plus faiblement. Faible, il est fait pour croiser dans le Vide sans ergol, avec le soleil de ses panneaux : laisse le décollage aux [[RocketNozzle|tuyères]]. Son jet luit de cyan tant qu’il pousse.

{{recipe IonThruster}}

### La prise de bord et la borne de quai

Une [[ShipPlug|prise de bord]] sur un véhicule le recharge à une [[ShoreSocket|borne de quai]] posée dans le monde, sur un réseau du quai : un ponton, une aire d’atterrissage, une station.

- Pose la borne là où le vaisseau se pose, sur le réseau du quai, et la prise sur le vaisseau là où sa face avant s’appuie contre la borne quand le vaisseau est amarré. Une prise posée contre un bloc pointe à l’opposé ; une borne te fait face quand tu la poses.
- La prise est branchée tant que son véhicule est au repos : ancré, ou plus lent qu’un demi-bloc par seconde. Une fois branchée, elle ne se débranche qu’au-delà d’un bloc par seconde. Débranchée, elle dit *Débranché*.
- Le courant va dans un seul sens, du quai au vaisseau : la borne tire jusqu’à 4 kW de son réseau, et la prise le donne aux batteries et aux machines à bord comme le ferait une génératrice, par un tampon de 8 kJ. À bord, elle passe après le soleil et avant que les génératrices brûlent le réservoir. Rien ne se crée ni ne se perd en chemin. Un vaisseau dont les batteries sont pleines ne tire rien : la borne dit *Plein*.
- Une borne n’alimente qu’une prise. Leurs faces avant s’allument, avec un déclic, tant que le courant passe. Débranchée, la prise donne encore ce qui reste dans son tampon.

{{recipe ShipPlug}}

{{recipe ShoreSocket}}

### À la barre

À la barre d’un véhicule qui a des batteries, la ligne au-dessus de la barre d’objets ajoute leur charge, toutes ensemble, ou dit qu’elles sont à plat. Avec des moteurs électriques ou des propulseurs ioniques à bord, elle dit *Manque de courant* quand ils ont reçu moins de la moitié de ce qu’ils demandaient : les batteries s’épuisent.

Le [[Multimeter|multimètre]] lit les blocs d’un véhicule comme ceux du monde : vise-en un à portée, à bord ou depuis le côté.

## Ce que dit une machine

| État | Sens |
|---|---|
| En marche | Elle fonctionne : un producteur donne, une machine reçoit tout ce qu’elle demande, un câble ou un disjoncteur transporte de l’énergie. |
| Au repos | Elle n’a rien à faire : rien à cuire, une bobine Tesla chargée qui attend, un producteur dont personne n’a besoin, une batterie qui ne prend ni ne rend rien, un paratonnerre qui attend la foudre. |
| Sous-alimenté | Une machine qui reçoit moins qu’elle ne demande, et travaille d’autant plus lentement. |
| Arrêté par le signal | Elle reçoit le signal. |
| Pas de combustible | Une génératrice qui n’a rien à brûler. |
| Pas de ciel | Un panneau solaire ou un paratonnerre sous un bloc. |
| Nuit | Un panneau solaire la nuit. |
| Pas de vent | Une éolienne au niveau de la mer ou plus bas. |
| Bloqué | Une éolienne dont le disque contient un bloc, ou le disque d’une autre éolienne. |
| Pas d’eau | Une roue à aubes sans eau qui coule ou qui tombe autour de son axe. |
| Plein | Une batterie qui contient tout ce qu’elle peut ; une foreuse dont les conteneurs sont pleins ; un [[AirRegenerator|régénérateur d’air]] dont la pièce est pleine d’air ; une [[ShoreSocket|borne de quai]] dont le vaisseau n’en prend plus. |
| Noyé | Une foreuse arrivée à de l’eau, de la lave ou un bloc sous l’eau. |
| Bloc incassable | Une foreuse arrivée à un bloc que rien ne casse. |
| Bute sur un contenant | Une foreuse arrivée à un bloc qui contient quelque chose. |
| Protégé | Une foreuse arrivée à un endroit qu’aucune explosion ne peut casser. |
| Au fond | Une foreuse arrivée au fond du monde. |
| En charge | Une batterie qui prend de l’énergie. |
| En décharge | Une batterie qui rend de l’énergie. |
| Ouvert | Un disjoncteur ouvert. |
| Non relié | Elle ne touche aucun autre bloc électrique. |
| Réseau trop grand | Son réseau dépasse la limite : rien n’y circule. |
| Pas sur un véhicule | Une éolienne, une roue à aubes, un paratonnerre, une foreuse, une bobine Tesla, un four à induction, un régénérateur d’air ou une borne de quai sur un véhicule : il lui faut le monde autour de lui, et il n’y fait rien. |
| Interdit par une règle | Une foreuse dans un monde dont la règle *drilling* est coupée. |
| Pas étanche | Un [[AirRegenerator|régénérateur d’air]] qui ne souffle dans aucune pièce étanche : muré, à l’air libre, ou dans une pièce percée. Il ne demande aucune puissance. |
| Seulement sur un véhicule | Une [[ShipPlug|prise de bord]], un [[ElectricMotor|moteur électrique]] ou un [[IonThruster|propulseur ionique]] dans le monde : il ne marche que sur un véhicule, et ne fait rien ici. |
| Débranché | Une [[ShipPlug|prise de bord]] dont la face avant ne s’appuie contre aucune [[ShoreSocket|borne de quai]], ou une borne contre laquelle aucune prise ne s’appuie. Une prise n’est branchée que tant que son véhicule est au repos : ancré, ou presque immobile. |

## Bon à savoir

- Seuls les blocs des chunks chargés comptent : un réseau qui s’étend dans un chunk non chargé fonctionne sans ce qui s’y trouve.
- L’eau et la lave qui coulent n’emportent jamais un bloc électrique ni le tuyau d’une foreuse : elles s’arrêtent contre eux comme contre un mur.
