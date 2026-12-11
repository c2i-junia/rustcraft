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

In the [[guide:space|Void]], above y 1 500, the sun is strongest: a panel that sees the sky gives twice its noon power, 300 W, by day and by night, in any weather.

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

An operator can forbid the drills: in a world whose rule *drilling* is off (*/gamerule drilling false*), a drill digs nothing and asks for no power: *Forbidden by a rule*.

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

## Aboard

A [[guide:vehicles|vehicle]] has networks of its own. Its electrical blocks that touch are connected as in the world, and run while it sails, rolls or flies: cables, breakers, batteries, solar panels, combustion generators, and the parts below. A vehicle's networks never join the world's, nor another vehicle's, even where their cables touch: only a ship plug carries power across, one way, from the shore to the ship.

- Wind turbines, water wheels, lightning rods, drills, Tesla coils, induction furnaces, air regenerators and shore sockets need the world around them: on a vehicle they do nothing and say *Not on vehicles*. A wire spool strings no line there.
- A solar panel aboard needs the sky above it, on the vehicle and in the world. It gives less as the vehicle leans, and nothing upside down; in the Void, twice its noon power, as on the ground.
- A [[CombustionGenerator|combustion generator]] aboard burns the vehicle's tank, the fuel of its engines, and not a slot of its own: use a fuel on it (right button) and it goes into the tank, as on an engine. While the vehicle is driven in Creative, it burns nothing.
- Batteries aboard keep their charge when the world is saved, and a battery torn off in a crash keeps its own.
- A vehicle wholly where the world is not loaded stands still, its networks too.

### Electric motor

[[ElectricMotor]] (1 kW): drives the propellers and wheels as an [[VehicleEngine|engine]] does, on the power aboard instead of fuel. It draws as much as the drive asks, up to 1 kW, and nothing idle or while the brake holds the wheels; at full power it drives as hard as an engine. Short of power, it drives that much weaker. Engines and motors pool their power: the engines give first, the motors the rest. A propeller in the Void, where it has nothing to push on, asks for nothing.

{{recipe ElectricMotor}}

### Ion thruster

[[IonThruster]] (3 kW): pushes the vehicle away from its nozzle on power alone, a third as hard as a [[VehicleThruster|thruster]], burning neither fuel nor ergol, and with no need of air: it pushes in the Void as on the ground. It draws as much of its 3 kW as its throttle asks; short of power, it pushes weaker. Weak, it is made for cruising in the Void without ergol, on the sun of its panels: leave the take-off to the [[RocketNozzle|rocket nozzles]]. Its jet glows cyan while it pushes.

{{recipe IonThruster}}

### Ship plug and shore socket

A [[ShipPlug|ship plug]] on a vehicle charges it from a [[ShoreSocket|shore socket]] standing in the world, on a network of the shore: a dock, a landing pad, a station.

- Put the socket where the ship rests, on the shore's network, and the plug on the ship where its front rests against the socket when the ship is moored. A plug placed against a block faces away from it; a socket faces you as you place it.
- The plug is plugged in while its vehicle rests: anchored, or slower than half a block a second. Once in, it comes out only past a block a second. Out, it is *Unplugged*.
- The power goes one way, from the shore to the ship: the socket draws up to 4 kW from its network, and the plug gives it to the batteries and machines aboard as a generator would, through a buffer of 8 kJ. Aboard, it comes after the sun and before the generators burn the tank. Nothing is made or lost on the way. A ship whose batteries are full draws nothing: the socket says *Full*.
- One socket feeds one plug. Their fronts light up, with a click, while energy flows. Unplugged, the plug still gives what is left in its buffer.

{{recipe ShipPlug}}

{{recipe ShoreSocket}}

### At the helm

At the helm of a vehicle with batteries, the line over the hotbar adds their charge, all of them together, or says that they are flat. With electric motors or ion thrusters aboard, it says *Short of power* when they got less than half of what they asked: the batteries are running out.

The [[Multimeter|multimeter]] reads the blocks of a vehicle as those of the world: aim at one within reach, aboard or from beside it.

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
