module: rustcraft:villages
# Villagers and trade

Every village has villagers of eight professions: farmers, smiths, cartographers, fishers,
shepherds, librarians, healers and masons. They buy what you have plenty of for [[Coin|Coins]],
and sell food, tools, armour, wool, books, potions, stone, and the way to the nearest dungeon.

## How to trade

- Use a villager (right click) to open its offers.
- A trade takes what it costs from your inventory and gives you the goods. It is refused if you
  cannot pay.
- The trade window closes if you move more than **5 blocks** away.
- Your first trade earns the achievement [[page:achievements|A Fair Price]].

### Coins

Coins are the only money, and nothing crafts them. Earn them by selling to villagers, or find
them: shipwreck chests hold 2 to 9 half the time, buried treasure chests 8 to 24, and a fishing
treasure can be 4 coins. See [[guide:structures|structures]] and [[guide:fishing|fishing]].

### Stock and restock

Each offer has a stock: how many times a villager makes it in a day. Once it is used up, the
offer waits. Every villager restocks all its offers **at sunrise**. Stock is counted per
villager, so two smiths sell twice as many swords.

### Levels

A villager gains experience with each trade, more for the offers of its higher levels, and rises
from **Novice** to Apprentice, Journeyman, Expert and **Master**. Each level unlocks the offers of
that level: the trade window shows the level of the villager, its experience, and the offers still
locked. The order of the offers below is that of their levels.

## The offers

{{table trading.offers | You give | You get | Per day | Directions to the nearest dungeon}}

### Directions to a dungeon

The cartographer's last offer gives no item: it tells you in the chat where the nearest dungeon
is, of any kind (ruin, crypt or sanctuary), searched within 2048 blocks. The answer names the
kind, the distance, one of eight compass points, and for crypts and sanctuaries how many blocks
up or down. For example: *"The nearest dungeon is a crypt, 100 blocks to the north, 40 blocks
down"*.

In a world without dungeons the reply is *"No dungeon is known in this world"*. Read more about
dungeons in [[guide:structures|structures]].

## Villagers

- By day a villager walks about its home and rests between walks. **At night it goes home and
  stays there.** It walks through doors, and stands still while it trades.
- Nothing can hurt a villager: blows, arrows and splash potions leave it be. Hostiles ignore
  villagers and hunt only players.

### Professions and workstations

Each small or big house of a village gets one villager, born inside it, with its workstation.
Professions go in turn in the order the houses are built. Each has its workstation: the compost
bin of the farmer, the smithing bench of the smith, the chart table of the cartographer, the fish
smoker of the fisher, the weaving loom of the shepherd, the reading desk of the librarian, the
remedy table of the healer and the stone saw of the mason. Other buildings, like the forge, the
granary or the fields, have no villager.

### A village that grows

By day, two villagers near each other have a child when a bed of their village has no villager
living by it, at most once every two days each. The child is born grown, beside the free bed,
and takes the profession of a workstation of the village that lacks a villager, else that of a
parent. Build beds and workstations in a village, and it grows.

## The order board

By the well of every village stands an order board. Use it (right click) to read the three
orders it posts today, hand in those you fulfilled, and see your reputation. Take an order with
**/orders take <number>** by the board; **/orders** lists yours and **/orders drop <number>** gives one
up. You hold three at most.

- **Deliver**: bring the goods to the board, which takes them.
- **Beat**: beat creatures of a kind once the order is taken.
- **Explore**: go to a place, then come back. The chat tells you when you got there.

An order pays coins and **reputation**. With 15 reputation, then 40, the boards post bigger
orders, paid better.
