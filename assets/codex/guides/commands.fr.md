# Commandes du chat

Les commandes se tapent dans le chat : appuie sur **T**, ou sur **/** pour ouvrir le chat avec la barre oblique déjà tapée. Pendant que tu écris, le chat propose des noms de commandes, des arguments et des noms d’objets : prends une suggestion avec **Tab**, passe de l’une à l’autre avec **Haut** et **Bas**. Une ligne qu’il sait déjà fausse affiche ce que le serveur répondrait.

## Qui peut les utiliser

- **En solo**, tu peux lancer toutes les commandes.
- **Sur un serveur**, seules */list* et */report* sont ouvertes à tous. Toutes les autres commandes, y compris celles ajoutées par des mods, sont réservées aux **opérateurs** ; les autres reçoivent « You must be an operator to use /… ». Voir [[guide:multiplayer|le multijoueur]] pour le devenir.
- La réponse à une commande n’est envoyée qu’à celui qui l’a tapée.

## Toutes les commandes

- */time set <dawn|day|noon|dusk|night|midnight|heures>* : saute à la prochaine fois que l’horloge l’indique ; */time add <heures>* laisse passer des heures.
- */give <objet> <quantité> [joueur]* : te donne des objets, ou en donne au joueur nommé.
- */gamemode <survival|creative|adventure|spectator>* : change ton propre mode de jeu.
- */spectator* : te passe en spectateur, ou te rend le mode que tu avais.
- */gamerule <règle> [true|false]* : active ou coupe une règle du monde, ou la donne.
- */weather <clear|rain|thunder> [secondes]* : fixe la météo.
- */difficulty <peaceful|easy|normal|hard>* : fixe la difficulté du monde.
- */locate <lieu>* : trouve le biome, village, donjon, naufrage ou biome de grotte le plus proche.
- */tp <x> <y> <z>* : vous emmène à ces coordonnées ; */tp <joueur>* vous emmène auprès d’un joueur.
- */giant <titan|wyrm|behemoth> [taille]* : fait venir un géant devant vous ; */giant kill* abat le plus proche. Voir [[guide:giants|les géants]].
- */fill <x1> <y1> <z1> <x2> <y2> <z2> <bloc> [remplissage] [forme] [cases]* : remplit la zone entre deux coins d’un bloc, ou d’*air* ; */undo* et */redo* annulent votre dernière édition et la refont. Voir [[guide:architect|le mode Architecte]].
- */setblock*, */replace*, */copy*, */cut*, */paste*, */stack*, */blueprint* : changent les blocs sans tes mains (voir Construire, plus bas).
- */summon <créature> [quantité] [x] [y] [z] [baby|tame|still]* : fait venir des créatures ; */kill <all|hostiles|animals|items|créature|id> [rayon] [tame]* les fait disparaître (voir Les créatures, plus bas).
- */effect*, */heal*, */clear*, */enchant*, */spawnpoint* : agissent sur toi, ou sur un joueur (voir Les joueurs, plus bas).
- */explode*, */lightning*, */sound*, */title* : pour le spectacle (voir plus bas).
- */find <bloc> [rayon]* : donne le bloc d’une sorte le plus proche, jusqu’à 128 blocs ; */seed* donne la graine du monde.
- */agent <on|off>* : en solo, laisse un programme de votre ordinateur, un agent IA comme Claude Code, agir dans votre monde en votre nom pendant que vous jouez : voir où vous êtes, lire les blocs, construire, lancer des commandes, écrire dans le chat. Chacune de ses constructions est une édition que */undo* annule. Fermé tant que vous ne l’ouvrez pas ; */agent off*, ou quitter le monde, le ferme.
- */claude <message>* : en solo, parle à Claude depuis le chat, si Claude Code est installé et connecté sur votre ordinateur. Claude confie le travail à des agents, qui agissent dans votre monde en votre nom (constructions, commandes, objets, et ce que font vos mains : votre inventaire, votre armure, les clics), jusqu’à quatre à la fois ; il reste libre pour parler, et vous prévient quand chacun a fini. Il voit le terrain, s’en fait des images sous tous les angles, construit des formes entières et remplit les coffres de là où il est : il ne vous déplace jamais, sauf si vous le lui demandez (*/claude téléporte-moi au village*). Chaque construction est une édition que */undo* annule. Un badge en haut à droite dit ce que fait chacun : cliquez dessus, appuyez sur F12 ou tapez */claude* seul pour voir tous les fils, suivre leur travail, leur écrire ou les arrêter.
- */list* : nomme les joueurs en ligne. Ouverte à tous.
- */report <joueur> <raison>* : signale un joueur aux modérateurs du serveur officiel. Ouverte à tous.
- */op <joueur>*, */deop <joueur>* : fait d’un joueur un opérateur, ou lui retire ce rang.
- */kick <joueur> [motif]* : déconnecte un joueur.
- */ban <joueur> [motif]*, */pardon <joueur>* : bannit un joueur, ou lève le bannissement.
- */whitelist <on|off|list>*, */whitelist <add|remove> <joueur>* : gère la liste blanche.

Les mots entre *<chevrons>* sont obligatoires ; *[motif]* peut être omis. *a|b* signifie l’un des deux mots. Les mots-clés comme *day*, *creative* ou *add* s’écrivent tels quels, en anglais.

## /give

- */give oak_log 64*
- */give iron_ingot 10*
- */give diamond_sword 1*

La quantité est obligatoire, et doit être un nombre entier supérieur à 0. Les objets vont à toi, le joueur qui a tapé la commande, ou au joueur que tu nommes ensuite : */give oak_log 64 Alice*. Ce qui ne tient pas dans ton inventaire tombe à tes pieds, jusqu’à 36 piles de plus ; au-delà, c’est perdu, et la réponse dit combien.

### Noms d’objets

Le nom d’un objet est son nom anglais en minuscules, avec des tirets bas à la place des espaces : [[OakLog|la bûche de chêne]] est *oak_log*, [[IronIngot|le lingot de fer]] est *iron_ingot*. La casse n’a pas d’importance, et *OakLog* fonctionne aussi. Le chat suggère les noms pendant que tu les tapes.

Quelques objets ont un nom de commande différent de celui que tu vois :

{{table commands.renamed | Objet | Nom de commande}}

Tous les objets figurent sur la [[page:items|page des objets]].

## /time

*/time set day* (ou *noon*) saute au prochain midi, */time set night* (ou *midnight*) à la prochaine minuit, *dawn* et *dusk* à 6 et 18 heures ; un nombre est une heure du jour : */time set 7.5*. */time add 3* laisse passer trois heures. L’horloge ne recule jamais, et sur un serveur l’heure change pour tout le monde. Voir [[guide:weather|le jour, la nuit et la météo]].

## /weather

*/weather clear*, */weather rain* ou */weather thunder* lance cette météo pour la durée qu’elle aurait eue d’elle-même, ou pour les secondes que tu dis (*/weather rain 600*), puis le cycle reprend comme d’habitude. Elle s’applique à tout le monde.

## /gamemode

*/gamemode creative*, */gamemode survival* ou */gamemode adventure* change seulement ton propre mode de jeu. La casse n’a pas d’importance. Quitter le créatif en volant te fait atterrir. */spectator* te passe en spectateur : tu voles à travers les blocs sans être vu et ne touches à rien ; tapée à nouveau, elle te rend le mode que tu avais. Voir [[guide:game-modes|les modes de jeu]].

## /gamerule

*/gamerule hunger false* coupe une règle du monde, *true* la rétablit ; */gamerule hunger* la donne. Toutes les règles sauf *keep_inventory* sont actives dans un nouveau monde, sauf si son panneau Règles les a changées, et le monde les garde quand il est enregistré.

- *hunger* : la nourriture baisse. Coupée, elle reste pleine.
- *natural_regen* : la santé revient seule. Coupée, seules les potions soignent.
- *fall_damage* : les chutes blessent.
- *mob_spawning* : les créatures viennent d’elles-mêmes. Coupée, seuls les œufs en font venir.
- *item_drops* : ce qui est cassé ou tué lâche ses objets, et les morts les leurs. Coupée, rien ne tombe, et les morts gardent leur inventaire.
- *keep_inventory* : coupée par défaut. Active, les morts gardent leur inventaire et leur expérience ; ce qui est cassé ou tué lâche toujours ses objets : */gamerule keep_inventory true*.
- *daylight_cycle* : le jour passe. Coupée, l’heure reste figée.
- *weather* : la météo change seule. Coupée, elle reste telle quelle.
- *pvp* : les joueurs peuvent se blesser entre eux.
- *combat* : la façon dont les joueurs se battent avec leurs armes, *crossed* (le fer croisé, par défaut) ou *classic* : */gamerule combat classic*. Le classique garde les anciennes règles : coups bâclés, critiques en sautant, un moment intouchable après chaque coup, et une hache qui renverse le bouclier.

Une règle par famille de mouvements, que les jeux du réseau officiel règlent pour le leur (pas d’escalade sur un parcours, rien qui sauve un joueur poussé hors d’une arène) :

- *sliding* : la glissade, le saut long qui en sort et la roulade. Coupée, Glisser / rouler ne fait rien, et une rude chute blesse aussitôt.
- *mantling* : un rebord d’un ou deux blocs se gravit. Coupée, il t’arrête.
- *wall_kicking* : Sauter en l’air contre un mur rebondit dessus.
- *gliding* : les ailes s’ouvrent. Coupée, elles ne s’ouvrent pas, et un vol plané les replie.
- *flapping* : les pouvoirs des ailes : les battements, l’élan des [[StormWings]], le surplace des [[VeilWings]], et les coups d’ailes d’une vouivre montée. Coupée, les ailes ne font que planer, et une vouivre descend en planant.
- *grappling* : le crochet d’un grappin à chaîne ou d’un lien de lumière s’accroche. Coupée, il n’est pas lancé, et une chaîne tendue se lâche.
- *ziplining* : les joueurs se suspendent aux tyroliennes. Coupée, un câble ne s’attrape pas, et qui y pend le lâche.
- *bouncing* : les champignons rebondissants te renvoient en l’air. Coupée, leurs chapeaux ne font qu’amortir la chute.
- *blinking* : les runes d’éther (le pas d’éther, la colonne ascendante et le pont d’éther). Coupée, aucune rune n’est lancée ; une colonne ou un pont déjà lancé va jusqu’au bout.
- *climbing* : les [[IceAxe|piolets]] mordent dans les murs. Coupée, ils ne mordent pas, et qui grimpe lâche prise.
- *air_jumping* : la [[GustAnklet|chevillière de rafale]] saute une fois de plus en l’air. Coupée, un appui sur Sauter en l’air ne saute pas.
- *rocketing* : les [[RocketBoots|bottes-fusées]] poussent tant que Sauter est tenu en l’air. Coupée, elles ne poussent rien.
- *slow_falling* : la [[DownCape|cape de duvet]] retient une chute tant que Sauter est tenu. Coupée, elle ne retient rien.
- *charged_jumping* : les [[SpringSoles|semelles-ressort]] chargent un saut tant que S’accroupir est tenu au sol, et relèvent un rebond. Coupée, le saut est ordinaire.
- *slamming* : les [[AnvilHeels|talons d’enclume]] écrasent sur un appui de S’accroupir en l’air. Coupée, ils n’écrasent pas.
- *gusting* : le [[GustBellows|soufflet de rafale]] souffle sur un appui de la touche d’accessoire. Coupée, il ne souffle rien.
- *dashing* : le [[DashBracer|brassard de ruée]] fonce sur un appui de la touche d’accessoire. Coupée, il ne fonce pas.
- *jetpacking* : le [[Jetpack|jetpack]] pousse et freine là où tu pèses peu. Coupée, il ne pousse rien.
- *magnetising* : les [[MagneticBoots|bottes magnétiques]] te tiennent à ce contre quoi tu dérives. Coupée, elles n’attrapent rien et lâchent.

## /difficulty

*/difficulty peaceful*, *easy*, *normal* ou *hard* fixe la difficulté du monde. Paisible retire toutes les créatures hostiles dès le tick suivant. L’effet de la difficulté sur les dégâts des hostiles est expliqué sur la [[guide:combat|page du combat]].

## /locate

*/locate* trouve le lieu le plus proche d’un genre donné et répond avec ses coordonnées et sa distance, par exemple « The nearest village is at 412 -880, 976 blocks away ». Une recherche peut prendre un moment ; la réponse arrive quand elle est terminée.

| Commande | Trouve | Les coordonnées de |
|---|---|---|
| */locate biome <biome>* | Un biome, à moins de 4096 blocs | Une colonne de celui-ci (X et Z) |
| */locate village* | Un village, à moins de 4096 blocs | Son centre (X et Z) |
| */locate ruin* | Une ruine, à moins de 2048 blocs | Sa porte (X, Y et Z) |
| */locate crypt* | Une crypte, à moins de 2048 blocs | Sa porte (X, Y et Z) |
| */locate sanctuary* | Un sanctuaire, à moins de 2048 blocs | Sa porte (X, Y et Z) |
| */locate shipwreck* | Une épave, à moins de 2048 blocs | Son coffre (X, Y et Z) |
| */locate lush_caves* | Des grottes luxuriantes, à moins de 2048 blocs | Un endroit à l’intérieur (X, Y et Z) |
| */locate crystal_caves* | Des grottes de cristal, à moins de 2048 blocs | Un endroit à l’intérieur (X, Y et Z) |
| */locate basalt_galleries* | Des galeries de basalte, à moins de 2048 blocs | Un endroit à l’intérieur (X, Y et Z) |

- Les grottes luxuriantes, les grottes de cristal et les galeries de basalte n’existent que dans les mondes profonds.
- Un monde créé sans villages ni donjons répond qu’il n’en a pas.
- Voir [[guide:structures|les structures]] pour ce que contiennent les villages et les donjons.

### Clés de biomes

*/locate biome* prend la clé d’un biome, comme */locate biome jungle*. Un biome ajouté par un mod s’écrit avec son espace de noms, comme *mymod:name* ; ceux du jeu de base peuvent aussi s’écrire *rustcraft:jungle*.

{{table commands.biomes | Biome | Clé}}

## /tp

*/tp 412 70 -880* vous emmène là, les pieds à la hauteur 70 : un X ou un Z entier est le milieu de son bloc. Une coordonnée écrite *~* est celle où vous êtes, et *~10* ou *~-10* à tant de blocs d’elle : */tp ~ ~50 ~* vous élève de 50 blocs. Choisissez une hauteur au-dessus du sol, sinon vous arrivez dedans ; les coordonnées que répond */locate* sont un bon départ.

*/tp Alice* vous emmène là où se tient Alice, sur un mur aussi si elle y marche ; un nom à espaces s’écrit entre guillemets : */tp "Bad Guy"*.

## Construire

Ces commandes changent les blocs comme le [[guide:architect|mode Architecte]], sans ses outils : chacune est une seule édition, que */undo* annule. Les coordonnées peuvent s’écrire *~*, comme pour */tp*.

- */fill 0 64 0 10 70 10 stone hollow* : après le bloc, dans cet ordre et chacun si tu le veux, les cases remplies (*solid*, *hollow*, *walls*, *outline*), la forme (*cuboid*, *cylinder*, *sphere*) et les cases qui peuvent changer (*all*, *empty* pour celles qui sont vides, *blocks* pour celles qui ne le sont pas).
- */setblock ~ ~ ~5 oak_door@south* : pose un bloc ; une porte ou un lit arrive entier.
- */replace 0 64 0 10 70 10 stone glass* : change tous les blocs d’une sorte pour une autre dans une zone ; *air* marche des deux côtés.
- */copy 0 64 0 10 70 10*, puis */paste 40 64 0 90 skip_air* : copie une zone, puis la pose avec son coin le plus bas à cet endroit, tournée de 90, 180 ou 270 degrés, sans ses cases vides si tu dis *skip_air*. */cut* copie, puis vide.
- */stack 0 64 0 10 70 10 east 3* : répète une zone trois fois vers le nord (*north*), le sud (*south*), l’est (*east*), l’ouest (*west*), le haut (*up*) ou le bas (*down*).
- */blueprint save cabane 0 64 0 10 70 10* garde une zone dans ton dossier de jeu, */blueprint load cabane* la copie, prête pour */paste* dans n’importe quel monde, et */blueprint list* les nomme.

Un bloc se nomme comme dans */give*, avec son orientation après un *@* s’il en a une : *oak_stairs@north*. Plusieurs séparés par des virgules font un mélange : *stone,stone,cobblestone*, c’est deux tiers de pierre.

## Les créatures

- */summon sheep* : un mouton là où tu vises, ou juste devant toi. */summon wolf 3 ~ ~ ~10 tame* : trois loups apprivoisés dix blocs au sud. *baby* en fait un petit, et *still* le garde où il est. Jusqu’à 64 à la fois ; les boss viennent à leur façon, et les géants avec */giant*.
- */kill hostiles* : fait disparaître les créatures hostiles à moins de 64 blocs, ou du rayon que tu donnes : */kill sheep 20*. *items* enlève ce qui traîne par terre. Les boss, les montures qui ont un cavalier et les créatures apprivoisées restent, et la réponse dit combien ont été épargnés et pourquoi. Pour faire aussi disparaître tes propres créatures apprivoisées, nomme leur espèce et ajoute *tame* : */kill wolf 8 tame*. Celles des autres joueurs restent toujours. L’id d’une créature, que Claude peut lire, ne fait disparaître que celle-là.

## Les joueurs

- */effect swiftness 60 2* : l’effet, ses secondes, son niveau, et un joueur si ce n’est pas pour toi : */effect swiftness 60 2 Alice*. */effect clear* les arrête tous.
- */heal* : rend toute la santé et la nourriture.
- */clear dirt* : te retire un objet, */clear all* tout sauf les accessoires que tu portes.
- */enchant sharpness 3* : enchante l’objet que tu tiens, à son plus haut niveau si tu n’en dis pas.
- */spawnpoint* : tu reviens ici quand tu meurs, jusqu’à ce que tu dormes dans un lit ; */spawnpoint 0 64 0* pour un autre endroit.

## Pour le spectacle

- */explode ~ ~ ~20 6* : une explosion de cette puissance à cet endroit, 4 pour celle d’une TNT, 12 au plus. */undo* ne la répare pas.
- */lightning ~10 ~* : foudroie le bloc le plus haut d’une colonne.
- */sound mob/sheep/cry1* : joue un son pour les joueurs autour de toi, avec un volume de 0 à 4 si tu veux.
- */title Les portes s’ouvrent | à minuit* : affiche un titre sur tous les écrans, et après le *|* une ligne dessous.

## /list

*/list* répond avec les joueurs en ligne, par ordre alphabétique : « 2 players online: Alex, Steve ». Tout le monde peut la lancer.

## /report

Sur le serveur officiel, */report Alex insultes dans le chat* envoie à ses modérateurs un signalement d’Alex, qui doit être en ligne ; la raison est obligatoire, 200 caractères au plus. Tout le monde peut la lancer, quelques fois par heure. Ailleurs, elle répond qu’elle n’est disponible que sur le serveur officiel. Sur tous les serveurs, le chat prend au plus 5 messages en 10 secondes d’un même joueur.

## Commandes d’opérateur

Elles gèrent qui peut jouer sur un serveur dédié.

- */op Alex*, */deop Alex* : font d’Alex un opérateur, ou lui retirent ce rang.
- */kick Alex too loud* : déconnecte Alex, qui voit « You were kicked from the server: too loud ».
- */ban Alex griefing* : déconnecte Alex et le refuse dorénavant, avec le motif. */pardon Alex* lève le bannissement.
- */whitelist on* et */whitelist off* : quand elle est activée, seuls les joueurs de la liste blanche et les opérateurs peuvent rejoindre. */whitelist add Alex*, */whitelist remove Alex* et */whitelist list* la gèrent.

Les noms sont comparés sans tenir compte de la casse. Sauf pour */kick*, le joueur n’a pas besoin d’être en ligne. Un nom qui contient des espaces se met entre guillemets : */ban "Bad Guy"*. Sur un realm, les membres se gèrent plutôt depuis l’onglet Realms, et seule */kick* fonctionne.
