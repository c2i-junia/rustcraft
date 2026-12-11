module: rustcraft:electricity
# Electricity

Electricity carries energy from the machines that make it to the machines that use it. Burn fuel in a [[CombustionGenerator|combustion generator]], or take it from the sun, the wind, the water and the storms; run [[PowerCable|power cables]] to your machines; keep what is left in [[Battery|batteries]]. With it, [[InductionFurnace|induction furnaces]] smelt without fuel of their own, a [[Drill|drill]] digs a shaft down to the bottom of the world, and a [[TeslaCoil|Tesla coil]] guards your base at night.

Power is counted in watts (W): what a machine makes or uses each second. Energy is counted in joules (J): what a battery holds. Large values take a prefix: 1 kW is 1000 W, 1 kJ is 1000 J. A machine of 1 kW that runs for a second uses 1 kJ.

Most machines are made with a [[CopperCoil|copper coil]], eight copper wires around an iron ingot.

{{recipe CopperCoil}}

## Networks

- Electrical blocks that touch by a face are connected: cable to cable, cable to machine, machine to machine. There is no direction to get wrong.
- All the blocks connected together form a network. Each moment, the network shares what its producers make among its consumers.
- The sun, the wind and the water give first, for free. Generators burn only for the rest, and to charge the batteries.
- What the consumers do not use charges the batteries. When the producers fall short, the batteries make up the difference.
- When even the batteries cannot cover it, every consumer gets the same share of what it asks for, and works that much slower: the network is *starved*.
- Free energy that no consumer uses and no battery takes is lost: a turbine turns all the same.
- A cable glows while its network moves energy.
- A network can be very large, but not endless: past 32,768 blocks, nothing flows in it at all.
- Nothing explodes, burns or breaks because of a wiring mistake.

{{recipe PowerCable}}

## Producers

### Combustion generator

[[CombustionGenerator]] (1.5 kW): burns any furnace fuel. Open it (right button) and put the fuel in its slot, or let a [[Funnel|funnel]] at its side feed it; a funnel above it gives it nothing. A fuel gives 20 J for each tick it would burn in a furnace: a [[Coal|coal]] holds 32 kJ, about 21 seconds at full power. The generator burns only for the energy its network uses, so a coal smelts as many items in an induction furnace as in a furnace (8), only faster. It glows and smokes while it burns.

{{recipe CombustionGenerator}}

### Solar panel

[[SolarPanel]] (150 W): makes power from the daylight: all its power at noon, less in the morning and the evening, nothing at night. Rain halves it, a thunderstorm quarters it. It needs the open sky: no block above it, not even glass. It checks its sky every 5 seconds. Six panels run an induction furnace at noon.

{{recipe SolarPanel}}

### Wind turbine

[[WindTurbine]] (1.2 kW): makes power from the wind, which grows with height: nothing at the height of the sea (y 62) or below it, all of it 64 blocks above the sea (y 126) and higher, half of it halfway. The weather sets how much it gets there: 60% of its power in clear weather, 90% in rain, 120% in a thunderstorm. Slow gusts move that 20% up or down over half a minute.

Its rotor turns in front of the face that looked at you as you placed it: a disk 3 blocks in radius, 7 blocks across without its corners, around the cell before that face. Keep that disk free of blocks, and of the disk of another turbine: two turbines side by side need 7 blocks from one to the other. Otherwise its rotor cannot turn: the turbine shows only its hub, makes nothing and says *Blocked*. It checks its disk every 2 seconds.

{{recipe WindTurbine}}

### Water wheel

[[WaterWheel]] (up to 1.28 kW): makes power from moving water. Its axle points to where you stood as you placed it, and its wheel, 3 blocks across, stands across that axle: its paddles dip into the 8 cells around the wheel's block, in the wheel's plane. Each of them that holds flowing water scores a point, each that holds falling water two; still water, a source, scores nothing. A point gives 80 W, so falling water in all eight cells gives 1.28 kW. It checks its water every 2 seconds.

{{recipe WaterWheel}}

### Lightning rod

[[LightningRod]] (500 kJ a strike): catches the lightning. During a thunderstorm, a strike drawn within 64 blocks of a rod that sees the sky lands on the nearest such rod instead (see [[guide:weather|the weather]]). Its 500 kJ go at once into the batteries of the rod's network, past the 2 kW a battery takes otherwise, up to what they can hold; the rest is lost. One strike fills a battery and a quarter of another: join a rod to two of them. The rod glows hot for 5 seconds after a strike. A rod with a block above it, or one that receives the signal, catches nothing.

{{recipe LightningRod}}

## Storage

[[Battery]] (400 kJ): takes and gives up to 2 kW. Its front shows how full it is, in four bars. Full, it runs an induction furnace for about 8 minutes. Broken, it loses its charge.

{{recipe Battery}}

## Machines

### Induction furnace

[[InductionFurnace]] (800 W): a furnace without fuel. At full power it smelts an item in 5 seconds for 4 kJ, twice as fast as a furnace; starved, it slows down. Its dialog is a furnace's, with a power gauge where the fuel would go. A funnel above it fills it and a funnel below it empties it, as for a furnace; a funnel at its side gives it nothing. It glows while it works.

{{recipe InductionFurnace}}

### Drill

[[Drill]] (2 kW): digs the 3×3 column under it, a layer at a time, down to the bottom of the world. In each layer it digs the eight cells around the middle first, from the north clockwise, then the middle, where it lays a drill pipe before it goes down. A block costs 1 kJ, plus 1.5 kJ per point of its hardness: dirt 1.75 kJ, stone 3.25 kJ, a second and a half at full power. A layer of stone takes about 15 seconds.

What it digs goes into the container on top of the drill, else into one beside it: north, east, south, then west. With no container there, it falls on top of the drill. Break the drill and its pipe goes with it; the pipe has no item and drops nothing.

It never digs a layer it cannot dig whole. It stops, and says why:

- when its containers are all full: *Full*;
- at water, lava, or a block under water: *Flooded*;
- at a block nothing breaks, as bedrock or obsidian: *Unbreakable block*;
- at a block that holds something, as a chest, a furnace or an electrical machine: *Hit a container*;
- at a place no explosion may break, as a mod's protected area, a portal, or anywhere in a world where explosions break no block: *Shielded*;
- at the bottom of the world: *Reached the bottom*.

In a world whose rule *drilling* is off (*/gamerule drilling false*), a drill digs nothing and asks for no power: *Forbidden by a rule*.

{{recipe Drill}}

### Tesla coil

[[TeslaCoil]] (2 kW): guards a base. It charges a store of 2 kJ, in a second from empty. Once a second at most, charged, it strikes the nearest hostile creature it sees within 8 blocks of its top: an arc for 6 damage (3 hearts) and a small push, which spends its store. It never strikes a player, a villager, a tamed creature, a boss or a guardian.

{{recipe TeslaCoil}}

## Carrying power far

### Power poles and overhead lines

A [[PowerPole|power pole]] carries power as a cable does, and holds overhead lines. Hold a [[WireSpool|wire spool]] and use it on a pole, then on another pole: a line hangs between them, and joins their networks as if they touched. Each line takes a spool.

- The two poles may be up to 32 blocks apart, with nothing solid in the way of the line.
- A pole holds 4 lines at most. Two poles that touch are connected already.
- Use a spool on two poles a line joins, and the line comes down: you get its spool back.
- Break a pole, and its lines come down, each dropping its spool.
- A line carries power while the chunks of both its poles are loaded.

{{recipe PowerPole}}

{{recipe WireSpool}}

### Breakers

A [[Breaker]] carries power as a cable does while it is closed. Use it (right button) to open or close it. A signal opens it while it lasts; it closes again when the signal goes, unless you opened it by hand. While the signal holds it open, using it only takes back an opening by hand. An open breaker connects nothing: it cuts its network in two, and each side runs on its own. Put one between a part of your base and the rest, and a lever beside it turns that part off.

{{recipe Breaker}}

## The signal

Electricity and the signal work together:

- A producer or a machine that receives the signal stops: a generator stops burning, a panel, a turbine or a wheel makes nothing, a rod catches no lightning, an induction furnace stops smelting, a drill stops digging, a Tesla coil stops charging and striking. A [[Lever|lever]] beside a generator turns it off.
- A breaker that receives the signal opens.
- A battery does not stop. A [[Gauge|signal gauge]] with a battery behind it reads how full it is, as it reads a chest: 0 when empty, up to 15 when full.

## The multimeter

Hold a [[Multimeter]] and aim at an electrical block within reach: a card at the top right shows what it reads.

- The machine: what it is, what it is doing, the power it gives (+) or takes (-), and the energy it holds.
- Its network: the power made, asked and delivered, the energy stored out of what its batteries can hold, the satisfaction (the share of what was asked that was delivered), and how many producers, storages, consumers and conductors it has.
- A graph of the last 30 seconds: the bars of what was made, and the marks of what was asked.

{{recipe Multimeter}}

## What a machine says

| Status | Meaning |
|---|---|
| Working | It runs: a producer gives, a machine gets all it asks for, a cable or a breaker carries energy. |
| Idle | It has nothing to do: nothing to smelt, a Tesla coil charged and waiting, a producer whose power nobody needs, a battery that neither takes nor gives, a rod waiting for the lightning. |
| Starved | A machine that gets less than it asks for, and works that much slower. |
| Stopped by the signal | It receives the signal. |
| No fuel | A generator with nothing to burn. |
| No sky | A solar panel or a lightning rod with a block above it. |
| Night | A solar panel at night. |
| No wind | A wind turbine at the height of the sea or lower. |
| Blocked | A wind turbine whose disk holds a block, or the disk of another turbine. |
| No water | A water wheel with no flowing or falling water around its axle. |
| Full | A battery that holds all it can; a drill whose containers are full; an [[AirRegenerator|air regenerator]] whose room is full of air; a [[ShoreSocket|shore socket]] whose ship takes no more. |
| Flooded | A drill that reached water, lava or a block under water. |
| Unbreakable block | A drill that reached a block nothing breaks. |
| Hit a container | A drill that reached a block that holds something. |
| Shielded | A drill that reached a place no explosion may break. |
| Reached the bottom | A drill at the bottom of the world. |
| Charging | A battery taking energy. |
| Discharging | A battery giving energy. |
| Open | An open breaker. |
| Not connected | It touches no other electrical block. |
| Network too big | Its network is past the limit: nothing flows. |
| Not on vehicles | A wind turbine, a water wheel, a lightning rod, a drill, a Tesla coil, an induction furnace, an air regenerator or a shore socket on a vehicle: it needs the world around it, and does nothing there. |
| Forbidden by a rule | A drill in a world whose rule *drilling* is off. |
| Not sealed | An [[AirRegenerator|air regenerator]] that breathes into no sealed room: walled in, under the open air, or in a room with a hole. It asks for no power. |
| Only on vehicles | A [[ShipPlug|ship plug]], an [[ElectricMotor|electric motor]] or an [[IonThruster|ion thruster]] in the world: it works on a vehicle only, and does nothing here. |
| Unplugged | A [[ShipPlug|ship plug]] whose front rests against no [[ShoreSocket|shore socket]], or a socket no plug rests against. A plug is plugged in only while its vehicle rests: anchored, or nearly still. |

## Good to know

- Only the blocks of loaded chunks take part: a network that reaches into a chunk not loaded runs without what stands there.
- Flowing water and lava never wash away an electrical block nor a drill’s pipe: they stop against them as against a wall.
