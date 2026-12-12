# The solar system

Status: built (2026-12-12). Follows `space-floating.md`, `space-rising.md` and
`space-living.md`.

The moon was a cube hung over the spawn. It becomes a body of the sky: it goes around the Earth,
two planets do too, all are balls, and one flies between them freely with a ship that pushes in
every direction.

## 1. Frames

The blocks of a chunk map do not move. So a planet keeps its blocks at a fixed place of the map,
its **home**, and what moves is the frame of that home. A point of the map lies in one frame, told
by its coordinates alone (`Solar::frame_of`), so nothing is added on the wire and nothing can
disagree:

| Frame | Where in the map | What moves |
|---|---|---|
| `Earth` | the world, up to the ceiling (y 1 600) | the sky |
| `Planet(i)` | around the home of a planet (y 4 100 to 4 200), as far as its domain, 1.6 radii + 120 blocks | the sky |
| `Space` | a ball of the map over y 4 800, the middle of the Earth at (0, 10 450, 0) | the planets, on their orbits |

No block is generated in `Space` but the belt's. The Earth is drawn there as a ball, and pulls
nothing: a ship flies with inertia alone, as before in the Void.

**A crossing** (`Solar::crossing`) takes a traveller from a point of a frame to the point of the
other that is the same place of space at that time, keeping its motion seen from there:

- into and out of a planet's frame: a translation; its velocity loses or gains the planet's. A
  ship at rest beside a moving moon is seen to be left behind, one that matched it lands on it;
- out of the world: the flat land is wrapped on the ball, a block of the sea a block of the ball,
  from the middle of the square of 2 048 blocks one left from (its **sky anchor**, kept by each
  player and each vehicle): the way up becomes the way out;
- back into the world: the column under one's way from the middle of the Earth, its down the
  ball's middle. Coming back on another side of the Earth is landing on other land, up to
  5 000 blocks from where one left.

One comes into a frame 16 blocks farther in than one leaves it, so that nobody goes to and fro.
The server decides of every crossing. A vehicle crosses with all who are aboard, and a player
afoot alone. The view is carried too: the sky and the ship stay where they were in it. A pilot in
space keeps that view; a player on its feet is then set upright slowly (`GravityTurn::cross`).

**The sky from the Earth.** From the ground (under y 400) everybody sees the sky of the top of the
ball: the same sun, the same moon. From there to the ceiling, the sky turns to the one over that
land (`Solar::view`), so that nothing jumps at the crossing.

**Time** is the world's clock. `/time set` and a night slept through move the planets; a world
whose day stands still has them stand still. Where one stands, on a planet's home, does not move.
The server tells the clients the time of the planets (`PlanetClock`), so that all draw them where
the crossings take them.

**Not yet.** Mobs and dropped items do not cross, nor does a player on a mount. What is left
standing in the open space is swept by a planet that comes through. Turning the rule
`daylight_cycle` back on moves the planets by up to a day at once.

## 2. The bodies

| | Earth | Pâle (the moon) | Rouille (Rust) | Givre (Frost) |
|---|---|---|---|---|
| Radius | 1 600 | 192 | 240 | 208 |
| Weight | 1 | 0.4 | 0.6 | 0.5 |
| Air | whole | none | 0.3: parachutes hold, not breathed | none |
| Orbit | | 5 200, behind the sun by a turn in 8 days | 7 600, in 2 days | 10 400, in 3 days |
| Ground | | regolith, craters | dunes, mesas, canyons | ice plates, crevasses, crystals |

The moon's orbit is on the sun's path, full on the first day: the phases the game had come out of
its lighting by the sun. It replaces the moon that was drawn on the sky, in a world with the pack.
It keeps the home of the Pâle of before: what was built on it stays.
The orbits of Rouille and Givre lean by 40° and 29° from the horizon of the spawn, about the most
that keeps them over the bottom of the open space: both rise well into the sky, by day and by night.

**Their look.** The Earth and the planets are drawn by one path (`client/src/world/vault_look/solar`):
a ball whose colours and relief are painted once on a worker into cube maps, lit by the sun. The
Earth's are the land itself, wrapped, from the height where its curve shows; a planet's come from
the blocks and the kind of relief its pack tells, painted again from its chunks once a player has
seen them. The light of the night is that of the nearest lit planet.

A planet is a **round** `Body`: its norm is the distance. Its gravity for who walks stays one of
six ways, toward the face of the cube around it; between two faces the ground slopes by 45°, and
the body turns over as it did on the edges of the Pâle. For a ship it is the way to the middle.

**The belt.** The asteroids leave the band over the world for a ring around the Earth, between
3 700 and 4 500 blocks from its middle, 500 blocks wide, upright over the spawn, across the moon's
path.

## 3. Flying

Inspired by the ships of space games where one has six ways to push and nothing to brake with but
one's engines.

- **Ways to push.** A thruster pushes whenever its push helps what the pilot asks: ahead and
  back, aside, up and down. A ship without a thruster toward a way cannot push that way: braking
  needs retro-thrusters. A small **maneuvering thruster** makes these cheap: a quarter of a
  nozzle's push, on ergol too.
- **Turning.** In the weightless and over a planet, the mouse turns the ship (a gyroscope does the
  work), two keys roll it. On the ground and in the air under the vault, the helm is what it was.
- **Inertial dampeners.** On (the default), the ship cancels what drift the pilot does not ask
  for, with its thrusters, and holds against a planet's weight. Off, it coasts for nothing.
- **Reference.** Speeds are told against a body: the nearest, or the one locked on. Matching
  velocity is asking the dampeners to bring the ship to rest against the locked one.
- **The instruments.** A panel draws the ship with its six ways of pushing, each with how hard it
  pushes now and whether it has any thruster; the speed, the ergol, the dampeners; the locked body
  with its distance and closing speed; marks on the way the ship goes and the way opposite.
- **Speed.** 120 blocks/s in the open space, 60 in the world, near the ground of a planet and in
  the belt, whose chunks must load in time. A ship at that speed holds its weight and burns no
  more, whatever its pilot asks (`forces::cruise_throttles`).

A ship in the open space does not wait for the chunks around it: nothing is there
(`Solar::is_open`).

## 4. The contract of the mods

The worldgen's export `solar` gives the whole system (`Solar`, `docs/MODS.md`); the server checks
it (`Solar::check`: no frame meets another, no orbit goes through the Earth), tells the clients in
`AuthRegisterResponse::solar`, and its planets are bodies beside those of `bodies`.
