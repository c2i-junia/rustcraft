module: rustcraft:electricity
# Électricité

L'électricité porte l'énergie des machines qui la produisent aux machines qui s'en servent. Construisez une [[CombustionGenerator|génératrice à braise]], tirez-en des [[PowerCable|câbles électriques]], et vos [[InductionFurnace|fours à induction]] cuisent sans combustible à eux, pendant que des [[Battery|batteries]] gardent le surplus pour plus tard.

La puissance se compte en watts (W) : ce qu'une machine produit ou consomme chaque seconde. L'énergie se compte en joules (J) : ce que contient une batterie. Les grandes valeurs prennent un préfixe : 1 kW vaut 1000 W, 1 kJ vaut 1000 J.

La plupart des machines se fabriquent avec une [[CopperCoil|bobine de cuivre]], huit fils de cuivre autour d'un lingot de fer.

{{recipe CopperCoil}}

## Les réseaux

- Les blocs électriques qui se touchent par une face sont reliés : câble à câble, câble à machine, machine à machine. Aucun sens à respecter.
- Tous les blocs reliés ensemble forment un réseau. À chaque instant, le réseau partage ce que ses producteurs produisent entre ses consommateurs.
- Ce que les consommateurs n'utilisent pas charge les batteries. Quand les producteurs ne suffisent pas, les batteries comblent la différence.
- Quand même les batteries n'y suffisent pas, chaque consommateur reçoit la même part de ce qu'il demande, et travaille d'autant plus lentement : le réseau est *sous-alimenté*.
- Un câble s'illumine tant que son réseau fait circuler de l'énergie.
- Un réseau peut être très grand, mais pas sans fin : au-delà d'une limite, plus rien n'y circule.

{{recipe PowerCable}}

## Les producteurs

- [[CombustionGenerator]] (1,5 kW) : brûle tout combustible de four, mis à la main ou par un entonnoir. Elle ne brûle que pour l'énergie que son réseau utilise : un charbon cuit autant d'objets dans un four à induction que dans un four, seulement plus vite. Elle rougeoie tant qu'elle brûle.

{{recipe CombustionGenerator}}

## Le stockage

- [[Battery]] (400 kJ) : prend et rend jusqu'à 2 kW. Sa face avant montre sa charge en quatre barres, et une jauge placée derrière elle lit sa charge comme elle lit un coffre. Cassée, elle perd sa charge.

{{recipe Battery}}

## Les consommateurs

- [[InductionFurnace]] (800 W) : un four sans combustible. À pleine puissance, il cuit deux fois plus vite qu'un four ; sous-alimenté, il ralentit. Sa fenêtre montre une jauge de puissance à la place du combustible, et les entonnoirs le remplissent et le vident comme un four.

{{recipe InductionFurnace}}

## Le signal

Une machine qui reçoit le signal s'arrête : une génératrice cesse de brûler, un four à induction cesse de cuire. Un levier à côté d'une génératrice l'éteint.

## Le multimètre

Tenez un [[Multimeter]] et visez un bloc électrique à portée : une fiche en haut à droite montre ce qu'il mesure.

- La machine : ce qu'elle est, ce qu'elle fait, la puissance qu'elle rend (+) ou prend (-), et l'énergie qu'elle contient.
- Son réseau : la puissance produite, demandée et fournie, l'énergie stockée sur ce que ses batteries peuvent contenir, la satisfaction (la part de ce qui était demandé qui a été fournie), et combien il compte de producteurs, de stockages, de consommateurs et de conducteurs.
- Un graphique des 30 dernières secondes : les barres de ce qui a été produit, et les traits de ce qui a été demandé.

{{recipe Multimeter}}

## Ce que dit une machine

| État | Sens |
|---|---|
| En marche | Elle fonctionne. |
| Au repos | Elle n'a rien à faire : rien à cuire, rien à alimenter. |
| Sous-alimenté | Elle reçoit moins qu'elle ne demande, et travaille d'autant plus lentement. |
| Arrêté par le signal | Elle reçoit le signal. |
| Pas de combustible | Une génératrice qui n'a rien à brûler. |
| En charge, En décharge | Une batterie qui prend ou rend de l'énergie. |
| Pleine | Une batterie qui contient tout ce qu'elle peut. |
| Non relié | Elle ne touche aucun autre bloc électrique. |
| Réseau trop grand | Son réseau dépasse la limite : rien n'y circule. |
