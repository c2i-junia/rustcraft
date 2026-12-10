# Vehicles

Boats, cars, planes and airships are built block by block, then moved by physics: a vehicle floats on the water its hull pushes away, rolls on its wheels, flies on its wings. Any block can go into one; a few parts make it go.

## Building one

1. Place a [[VehicleCore|vehicle core]] where you want to start: it leaves the world's grid and becomes a vehicle of one block, anchored, so that it does not fall while you build.
2. Place blocks against it, and against the blocks placed on it: they are the vehicle's, not the world's. Break them as any block.
3. Put a helm where the driver sits: it faces the vehicle's forward.
4. Use the core (right button) with an empty hand, or a tool, to lift the anchor: the vehicle falls, floats or rolls. Use it again to drop the anchor where it is. You hear the chain, and a line over the hotbar says which it is. With a block in the hand, the right button places it against the core, as against any block.

Every part is crafted: the item browser shows how. In Creative, */vehicle spawn* launches a ready-made one in front of you: *raft*, *motorboat*, *buggy*, *biplane* or *airship*. */vehicle save <name>* keeps the vehicle nearest to you as a blueprint, which */vehicle spawn <name>* launches again.

## The parts

| Part | What it does |
|---|---|
| Helm | The driver's seat; the vehicle's forward is where it faces |
| Engine | Gives power to the propellers and wheels; more engines, more power. Burns fuel |
| Propeller | Pushes along its facing, in the air and four times harder in water; needs an engine |
| Wheel | Rolls on the ground, its axle along its facing; those ahead of the middle steer. Put them at the corners of the bottom layer: they hold the hull a little off the ground |
| Wing | A flat plate that lifts and steadies when air or water flows across it |
| Flap | A wing that the driver turns: elevator, aileron or rudder by where it is |
| Balloon | Lifts in the air, and holds the vehicle's height |
| Thruster | Pushes hard along its facing, without an engine; burns fuel twice as fast |
| Gyroscope | Keeps the vehicle upright and turns it about its up |

While you hold a part, the vehicle nearest to you shows how it will move: its centre of mass (gold), its forward (white), the way each propeller (green) and thruster (orange) pushes, each wing's lift (blue) and each wheel.

## Fuel

Engines and thrusters burn what a furnace burns: [[Coal|coal]], [[Charcoal|charcoal]], planks, sticks, a lava bucket. Use a fuel on an engine or a thruster (right button) to pour one into the vehicle's tank, which holds twenty coals; sneak to place a block against it instead. An engine at full power burns a coal in 80 seconds, as a furnace does; idle or anchored, a vehicle burns nothing. Out of fuel, its engines and thrusters stop; balloons, wings and gyroscopes need none. A vehicle launched by */vehicle spawn* comes with a full tank, and one driven in Creative burns nothing.

## Floating

Every block weighs as much as its material: planks float, stone and iron sink. Air closed in by the hull counts too: a hold walled on all sides and open only on top floats a heavy hull, until a hole in its floor or its walls lets the water in.

## Driving

Sit at the helm with the right button, and stand up with Sneak.

| Key | At the helm |
|---|---|
| Move forward, Move backward | Throttle, ahead or astern (slower) |
| Move left, Move right | Steer |
| Jump | Rise: climb on balloons, pull up on wings; on a car, which has nothing to climb with, the brake |
| Sprint | Sink, dive |

While you drive, a line over the hotbar tells the speed, the height and the fuel left. In third person the camera follows the whole vehicle.

A car whose wheels do not carry it, two on one side or one at each end, rests on its hull: the hull drags on the ground and the car barely moves. The line over the hotbar says so; put wheels at its four corners.

A level wing lifts as if tilted up a little: a plane built flat takes off once it goes fast enough. Pull up to climb sooner.

## Aboard

Walk on a moving deck as on the ground: you go with it, it turns under you and your view turns with it. Walk off its side, or let it lean too far, and you are in the world again, with the speed it had.

## Crashes

A hard crash tears off the blocks it hits, the softer first: glass and wool before wood, wood and stone before iron; they drop as items, but in a Creative world. A landing breaks nothing. A vehicle cut in two goes on as two vehicles, each with the speed it had.

A vehicle pushes aside whoever stands in its way; faster than 6 blocks a second, it hurts them too, the more the faster.

## Good to know

- A vehicle stops where the world is not loaded around it, and waits.
- A vehicle in the world is saved with it, at its place.
