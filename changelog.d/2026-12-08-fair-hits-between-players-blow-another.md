---
kind: feature
area: ui
protocol: true
---
Fair hits between players: a blow on another player is judged where your screen showed it, not where the server has it when your click arrives. Each input tells the server when the client was drawing the other players, and the server keeps their last half second to test the blow there, up to 300 ms back (enough for 150 ms of ping); the target's shield, its moment untouchable after a hit and its death are still judged as things are now, and a player who has since got behind a wall or more than a block out of reach is not hit. On a target circling and sliding around its striker, the blows seen on screen that the server refused went from 83 % (no ping) and 95 % (60 and 150 ms) to none. A blow on a player now shows on it for everyone near: pale sparks, golden ones for a critical or killing blow, and a pale arc when a shield stops it. A new rule, /gamerule combat crossed|classic (crossed by default), will choose between the coming crossing-blades combat and the classic one; both fight alike for now. Mods: rules.get-choice and rules.set-choice read and set it. Protocol 141: servers and clients must be updated together.
