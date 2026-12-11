module: rustcraft:electricity
# Electricity

Electricity carries energy from the machines that make it to the machines that use it. Build a [[CombustionGenerator|combustion generator]], run [[PowerCable|power cables]] from it, and your [[InductionFurnace|induction furnaces]] smelt without fuel of their own, while [[Battery|batteries]] keep what is left for later.

Power is counted in watts (W): what a machine makes or uses each second. Energy is counted in joules (J): what a battery holds. Large values take a prefix: 1 kW is 1000 W, 1 kJ is 1000 J.

Most machines are made with a [[CopperCoil|copper coil]], eight copper wires around an iron ingot.

{{recipe CopperCoil}}

## Networks

- Electrical blocks that touch by a face are connected: cable to cable, cable to machine, machine to machine. There is no direction to get wrong.
- All the blocks connected together form a network. Each moment, the network shares what its producers make among its consumers.
- What the consumers do not use charges the batteries. When the producers fall short, the batteries make up the difference.
- When even the batteries cannot cover it, every consumer gets the same share of what it asks for, and works that much slower: the network is *starved*.
- A cable glows while its network moves energy.
- A network can be very large, but not endless: past a limit, nothing flows in it at all.

{{recipe PowerCable}}

## Producers

- [[CombustionGenerator]] (1.5 kW): burns any furnace fuel, put in by hand or by a funnel. It burns only for the energy its network uses, so a coal smelts as many items in an induction furnace as in a furnace, only faster. It glows while it burns.

{{recipe CombustionGenerator}}

## Storage

- [[Battery]] (400 kJ): takes and gives up to 2 kW. Its front shows how full it is, in four bars, and a gauge behind it reads how full it is, as it reads a chest. Broken, it loses its charge.

{{recipe Battery}}

## Consumers

- [[InductionFurnace]] (800 W): a furnace without fuel. At full power it smelts twice as fast as a furnace; starved, it slows down. Its dialog shows a power gauge where the fuel would go, and funnels fill and empty it as they do a furnace.

{{recipe InductionFurnace}}

## The signal

A machine that receives the signal stops: a generator stops burning, an induction furnace stops smelting. A lever beside a generator turns it off.

## The multimeter

Hold a [[Multimeter]] and aim at an electrical block within reach: a card at the top right shows what it reads.

- The machine: what it is, what it is doing, the power it gives (+) or takes (-), and the energy it holds.
- Its network: the power made, asked and delivered, the energy stored out of what its batteries can hold, the satisfaction (the share of what was asked that was delivered), and how many producers, storages, consumers and conductors it has.
- A graph of the last 30 seconds: the bars of what was made, and the marks of what was asked.

{{recipe Multimeter}}

## What a machine says

| Status | Meaning |
|---|---|
| Working | It runs. |
| Idle | It has nothing to do: nothing to smelt, nothing to power. |
| Starved | It gets less than it asks for, and works that much slower. |
| Stopped by the signal | It receives the signal. |
| No fuel | A generator with nothing to burn. |
| Charging, Discharging | A battery taking or giving energy. |
| Full | A battery that holds all it can. |
| Not connected | It touches no other electrical block. |
| Network too big | Its network is past the limit: nothing flows. |
