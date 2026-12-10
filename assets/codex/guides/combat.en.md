# Combat

A blow does its full damage only once your weapon has recharged. Wait between swings, strike while falling for a critical hit, and let armour and a shield take what the creatures give back. Every weapon is listed on the [[page:weapons|weapons page]], every piece of armour on the [[page:armour|armour page]].

## Melee

Left click a creature within reach to hit it. A sword, a [[Spear]], the mace and a [[Dagger]] only strike: they break no block but a bed. The damage of a blow is built in four steps:

1. **The weapon's damage**: 1 bare-handed or with anything that is not a weapon, plus 1 per level of Sharpness.
2. **Effects**: [[effect:Strength]] adds 3 per level, [[effect:Weakness]] takes 2 per level away, never below 1.
3. **The recharge**: a full blow does all of it, a blow swung at once only a fifth. In between it grows with the square of the charge: half recharged gives 40%.
4. **A critical hit** multiplies the result by 1.5. Every blow does at least 1.

### Weapons and recharge

Holding the button swings again as soon as the weapon has recharged. Switching to another item starts the recharge again from zero. A bare hand recharges in 0.4 s.

{{table combat.melee | Weapon | Damage | Recharge | Damage per second | Wear per blow | Durability | None | Never wears}}

Swords do 4, axes 6 and the other tools 2, plus 1 for stone or bronze, 2 for iron and 3 for diamond; wood and gold add nothing. The pickaxe stands for the shovel and the hoe, which hit the same.

### Critical hits

A blow at least 90% recharged while you are **falling** (in the air, going down, not flying nor swimming) is critical: **x1.5 damage**. Jump, then strike on the way down.

### Sweeps

A sword blow at least 90% recharged while you stand **on the ground** also sweeps: every other creature within 2 blocks of the target, and in front of you, takes a third of the damage (at least 1).

### Reach and knockback

- You reach creatures **3 blocks** from your eyes, or **5 with a spear**.
- A full blow throws the creature back at 6 blocks a second, a hurried one at half that. The mace throws 2.2 times as far.
- A creature you hit cannot be hurt again for 0.5 s, and an animal you hit runs away for 5 s.
- A blow on another player is judged where your screen showed it, up to 300 ms back: your ping does not make you miss a player you hit on screen. Whether it is hurt, parried by a shield or still safe from a hit is judged as things are now, and a player who got behind a wall or out of reach since is not hit.
- A blow the server confirms holds the picture a moment, longer for a critical blow, a shield knocked down or a killing blow, and sparks on the side struck: white, gold for a critical blow, blue for a blow a shield stopped, wooden shards for a shield knocked down. A blow you take shows its side as a red mark around the crosshair. Each weapon whooshes as it swings and leaves a trail of its blade, in your team's colour, and a blow sounds of the armour it lands on.
- The [[mob:Stumpling]]'s bark parries blows from the front. An axe knocks its guard aside for 4 seconds, and axes deal it 1.5 times their damage.

### Weapon wear

Each blow that lands wears a sword, the mace or the [[Dagger]] by 1, and any other tool by 2: an axe or a pickaxe used as a weapon wears out twice as fast. The spear and the throwing axe never wear. Repair worn weapons at the [[Anvil]] (see [[page:enchanting|enchanting and the anvil]]).

## Crossing blades

The rule /gamerule combat chooses how players fight: **crossed** (the default) or **classic**. Everything above is the classic rules; under crossing blades, which every world uses unless an operator sets classic, a weapon fights as follows.

### Cadence

- There are no hurried blows: a click strikes only when the weapon has recharged, always for full damage. A click up to 0.15 s early is kept and strikes as soon as it can.
- The recharge gauge under the crosshair turns **gold** once full, for 0.25 s: a blow in that window chains. The third blow chained is a **finisher**: it winds up for 0.12 s, which your foe sees, throws twice as far and up, stuns longer, and your next blow waits 0.2 s more.
- A blow in the air after 0.25 s of falling or jumping is **aerial**: x1.25 damage. Jump crits are gone.

### Held blow

Hold the button 0.26 s to charge the held blow of your weapon; the blade glows gold for everyone. Let go after 0.44 s of charge, 0.7 s held in all, and it strikes, once the weapon has recharged (see Arsenal below; the sword **lunges**: a fencer's step of a block and a half along the ground, then a heavy blow, x1.35 damage, thrown 8 blocks a second, 45 posture; let go in the air, the lunge is dropped). Let go earlier and only the first blow struck. Raising your guard while charging is a **feint**: it costs you 15 posture.

While you charge, you walk at about two thirds of your speed, except with a spear. Your weapon draws back in your hand and the gauge under the crosshair fills in amber; once charged, the gauge turns gold, the weapon trembles and a click sounds. While your click breaks the block you aim at, as an axe on a tree, you mine and nothing charges.

### Guard and parry

- Hold the use button with a sword, a spear or a dagger and no shield in your off hand to raise your **guard**: up at once, it **halves the damage** of every blow from the front half of you, which does not stun you, and you walk at a third of your speed. It does not stop shots.
- A guard raised **0.17 s or less** before a blow is a **perfect parry**: still half the damage, but no posture lost, a golden flash and a chime, and your striker staggers for 0.6 s. Your next blow on it within 1.1 s is a **riposte**: x1.5 damage.
- A shield stops the damage whole. It rises at once too, and loses half as much posture. Its perfect parry staggers no one, but sends an arrow back the way it came.
- Against creatures too, the guard halves a blow and the shield stops it; a perfect parry makes the creature wait before it strikes again.

### Posture

Your posture holds 100 points, shown under the recharge gauge while it is not full. Each blow your guard meets drains it: 18 for a plain blow, 30 for a finisher, 45 for a lunge, 35 for a chop, 40 for a plunge or a heavy blow of a creature; an axe drains 1.6 times as much, and a shield half. Two chops of an axe break a full guard: no other weapon does it in two blows. It comes back at 28 a second after 0.9 s out of guard. At 0 your **guard breaks**: you stagger for 0.95 s, a blow on you within 1.3 s is a riposte, and your posture comes back to 55. This replaces the 5 seconds a shield was knocked down for.

### Hitstun

A player hit by another one has no moment untouchable: it is **stunned** instead, for 0.23 s after a plain blow, 0.52 s after a finisher and 0.48 s after a held blow. Stunned or staggered, it cannot strike, guard or slide, and moves slowly. Each blow of a chain does 15 % less than the one before (x0.85, x0.72...), until the target is back on the ground and no longer stunned. The blows of creatures, falls and fire still leave a moment untouchable.

### Living knockback

- A blow **adds** its push to how you were already moving instead of replacing it: running at your foe takes some of it away, a blow in the air on top of another throws farther. A plain blow throws about a block and a quarter, a finisher about nine. Sneaking no longer halves it.
- Thrown, hold a direction to bend the throw: along it you fly a fifth farther, against it a fifth shorter, across it a little to that side.
- **Tech**: thrown, press the slide and roll key less than 0.22 s before you land and you are up at once in a roll, the way you hold, out of the stun, with the chain of hits over and 0.22 s untouchable. No knee pads needed. It also halves the fall, but not in The Pass, where nothing softens one.
- **Wall splat**: thrown into a wall faster than 6.5 blocks a second (a finisher, a held blow, the mace), you splat against it in dust and shards: down for 0.65 s, unable to move or strike, and the next blow you take within 1.1 s is a riposte. Creatures thrown into a wall by your blows splat too: they lie still a moment and take x1.5 from your next blow.

### Momentum strikes

- **Momentum**: a blow struck running at your foe hits harder and throws farther, by up to 30 %: nothing at a walk, more the faster you go toward it, all of it from 16 blocks a second (a slide downhill, a dash of the Storm Wings, a swing of the grapple). A blow within 0.4 s of a wall-kick gains 15 % at least. A blow that gains 10 % or more bursts into warm embers with a heavier thud. The sword's lunge is its own step and gains nothing more.
- **Dodge**: on the ground with a sword, an axe, a spear, the mace or a dagger, the slide and roll key steps 3 blocks (2 with a dagger) the way you hold, or back if you hold nothing, and no blow of a player touches you for 0.15 s. You can dodge out of your guard, not while stunned, and once every 0.65 s. Sprinting into the key still slides, when you wear the Slide Greaves. No accessory needed; where slides are forbidden, so is the dodge.
- **Sweep**: sliding into a player sweeps it off its feet, once a slide: 2 damage, lifted up and stunned for 0.4 s.
- **Plunge**: in the air, at least a block and a half above the ground, hold sneak and click with a melee weapon: you dive straight down at 24 blocks a second. Where you land a shockwave shakes every player and creature within 2.8 blocks: x1.2 your weapon's damage (7 with an iron sword), 40 posture from a guard, 0.56 s of stun, thrown up and away. No guard parries it perfectly. You then recover for 0.26 s, unable to strike, guard or dodge. A jump from flat ground is too low to plunge.

### Arsenal

Each weapon has its own tap, held blow, plunge and use button:

- **Sword**: light, light, finisher; held, the lunge. A full blow on the ground also sweeps the players beside its target and ahead of you: a third of it each.
- **Axe**: held, a **chop** (x1.25 damage, 35 posture, 56 with the axe's weight): two break a full guard. Its plunge is a ground smash, which drains a guard as its blows do. The use button **hooks** instead of guarding: a raised guard or shield you face is pulled aside for 1.5 s, once every 2.5 s.
- **Spear**: taps reach 5 blocks; held, a **charge** whose damage grows with your speed toward the foe, up to twice at 13 blocks a second (half again at a sprint). Its plunge is a **dive**: x1.5 damage within 2 blocks. Its long guard pushes back whoever strikes it.
- **Mace**: slow blows that throw 2.2 times as far; held, a **quake** that shakes every player and creature within 3 blocks of your feet (x0.8 damage, thrown up), on the ground only. Its plunge **crushes** harder from higher: +10 % per block fallen past a block and a half, up to twice. It has no guard (a shield still rises), but it keeps its feet through its swing: from its charge until 0.35 s after its blow, the blows you take hurt but neither stun nor throw you.
- **[[Dagger]]**: quick (0.3 s), light, and **twice as hard in the back**: a blow from within 60° of straight behind your foe. Held, it is **thrown**: x1.5 damage where it lands, and it falls there as itself, to be picked up again. Its plunge is the sword's, and its dodge steps 2 blocks.
- **Shield in hand**: a tap **bashes**: little damage, a push, and the foe staggers 0.25 s.
- **Bare hand**: a tap **shoves**: 1 point and a big push, enough to throw a foe off an edge.

### For the audience

- **Duel bars**: when two players have traded blows within 8 blocks of each other for 3 seconds, with no one else in their fight, bars come at the top of the screen: each one's name, health and posture, and the hits it has chained (from 2, with no more than 1.5 s between two). They go 4 seconds after the last exchange. You see your own duel, else that of the player you watch, else the nearest within 32 blocks.
- **Highlights**: a line on the left of the screen for 4 seconds names who did what to whom: a perfect parry answered by a riposte within 1.5 s, a guard broken, a splat into a wall, a plunge, and a ring out (a player struck off a ledge who falls 4 blocks). You see those you are in, those of the player you watch, and those within 32 blocks.
- **Duel camera**: when the spectator camera of a mini-game follows a player in a duel, it frames both fighters from the side, comes closer for a moment after a perfect parry, and slows down on the killing blow.
- **Killcam**: brought down by another player, you see the last 3 seconds again through its eyes before the death screen. Jump or click to skip it.
- **[[mob:TrainingDummy|Training dummy]]**: a dummy from its spawn egg, in Creative, that never falls and tells you above the hotbar the damage of each blow and how it kept the rhythm of the golden window. Sneak and right-click it to make it strike back slowly, to practise your guard and your parry.
- **Duel**: in the waiting room of The Cage, the option **Rules: Duel** makes a game of two players a duel under crossing blades: the best of 3 rounds, no knock back to fall from and no centre to take, health that does not come back, and a round won by the last one standing, or at the time by more health. Its side panel counts the duels each player has won.

## Ranged weapons

Hold the use button (right click) to draw, release it to shoot.

### Bow

A [[Bow]] is fully drawn after 1 second; released before 0.15 s it shoots nothing. The arrow flies at up to 42 blocks a second and falls in a curve. Each Bow Power level adds 1 damage. Each shot uses one [[Arrow]] and wears the bow by 1. While you draw, you walk at 40% of your speed.

{{table combat.arrows | Draw | Arrow damage}}

### Crossbow

A [[Crossbow]] takes 1.25 s to load and shoots only once fully loaded. Its [[Bolt]] always does **11 damage** and goes through 2 creatures before stopping in a third.

### Throwing axe

The [[ThrowingAxe]] is swung back for up to 0.6 s and thrown: 4 damage on a quick throw, 8 on a full one. It falls to the ground as itself, to be picked up again. In melee it hits for 5 at the pace of an axe.

### Splash potions

[[SplashPoisonPotion]], [[SplashSlownessPotion]] and [[SplashWeaknessPotion]] are thrown like the throwing axe (0.6 s for a full throw) and burst where they land. They do no damage themselves: everyone within 4 blocks gets the effect, in full at the centre and half of it at the edge. See [[page:alchemy|alchemy]].

Arrows, bolts and thrown axes hit players as well as creatures, and a shield stops them. In creative, shooting takes no ammunition.

## Shield

Hold the use button to raise a [[Shield]]. It takes 0.25 s to come up, and while it is up you walk at half speed and cannot sprint.

- It stops every blow and shot from the **front half** of you, measured flat on the ground.
- It wears by the damage it stops (at least 1 per hit): 336 points in all.
- A [[mob:Roller]]'s charge or the [[mob:EmberMother]]'s blow knocks it down for 5 seconds.
- It works only **in a hand**: the main one, or the **off hand** while the main one holds a sword, an axe, a spear, the mace, a dagger or nothing, so you can fight and block at once. Left elsewhere on the hotbar, it does nothing.
- It cannot be raised while you ride, draw a bow, or hold food.

## Armour

Each point of armour absorbs **4%** of a hit. Each level of Protection on any piece adds 1% more. Armour points count up to 20, and the total never goes past 90%. What is absorbed below a whole point is carried over to the next hit, so the reduction is exact in the long run.

{{table combat.armour | Material | Helmet | Chestplate | Leggings | Boots | Full suit | Absorbed | Leather | Bronze | Iron | Diamond}}

A full diamond suit with Protection III on all four pieces absorbs 76 + 12 = 88% of a hit.

### Durability

Each hit armour reduces wears every piece you wear by 1.

{{table combat.durability | Material | Helmet | Chestplate | Leggings | Boots | Leather | Bronze | Iron | Diamond}}

### What armour does not reduce

Armour absorbs the blows and throws of creatures, arrows, fire and lava. It does **nothing** against falls, the void, drowning, starvation or poison. See [[guide:health|health and hunger]].

## Hostile creatures and difficulty

The difficulty of the world changes how hard hostiles strike. On **Peaceful** there are none. **Easy** roughly halves a blow (half, plus 1), **Hard** adds half again. Below ground, a hostile born in the Depths is 1.5 times as strong and one born in the Furnace twice as strong, before the difficulty is applied (see [[guide:depths|the depths]]).

{{table combat.strikes | Creature | Easy | Normal | Hard}}

Damage of one blow at the surface, in points of health (2 per heart), before armour. Every creature is described on the [[page:creatures|creatures page]].

## Experience

A creature you kill leaves an orb of experience. Only hostiles, the [[mob:Mossback]] and fish give any: other animals and villagers give none. Hostiles born in the Depths give 1.5 times as much, in the Furnace twice as much.

{{table combat.experience | Creature | Experience}}

Spend experience at the [[EngravingTable]] and the [[Anvil]].

## Riding into battle

While you ride a [[mob:Horse]], a [[mob:Donkey|donkey]] or a [[mob:Mule|mule]], your steed takes half of every blow a creature aims at you, rounded up, and you take the rest: a blow of 3 hurts the steed for 2 and you for 1. A shield cannot be raised in the saddle. See [[guide:animals|taming, breeding and riding]].
