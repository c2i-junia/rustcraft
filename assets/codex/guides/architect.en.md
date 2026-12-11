# The Architect mode

The Architect mode shapes the world in large strokes: a floor, a wall, a box of stone, a dome of glass, a hole in a hill, a building copied and laid again further on. It is for **operators** in **Creative**: in singleplayer, that is you. Press **Tab** to turn it on and off; a panel at the top left shows its settings and its keys.

While it is on, the mouse buttons draw instead of breaking and placing, and it reaches far: about 128 blocks.

## Drawing a box

- **Right click twice** builds. The first click starts on the face you aim at; move the aim and the box grows over the plane of that face, in green; the second click lays it, with the block in your hand.
- **Left click twice** carves, in red: the blocks of the box become air.
- **Alt and two clicks** select, in blue, without changing anything.
- Between the two clicks, the **wheel** thickens the box: up raises a build or deepens a carving, down goes the other way. With **Ctrl** it moves 8 blocks a notch.
- The other button drops the drawing.

Under the reticle, the size of the box and its count of blocks show as you draw. An edit holds at most 2,097,152 blocks: a box larger shows in red and is refused.

## The selection

The last box drawn is the selection, outlined in blue. Aim at one of its sides and turn the wheel: that side is pushed out or pulled in, and a cross marks it. Then, with **Alt** and a letter:

- **Alt+F** fills it with the block in hand, **Alt+D** (or **Delete**) clears it.
- **Alt+R** replaces, within it, every block like the one you aim at with the block in hand, or with air when your hand is empty.
- **Alt+C** copies it, **Alt+X** cuts it, **Alt+V** pastes: the copy follows your aim in orange, the wheel turns it a quarter at a time, a right click lays it, as many times as you like, and a left click ends the paste.
- **Alt+E** stacks it: copies of it line up the way you look, the wheel counts them (up to 64) and a right click lays them. A wall made longer, a tower higher, a row of pillars.
- **Alt+Q** forgets the selection.

The letters are those your keyboard prints: on an AZERTY keyboard, **Alt+Z** is the key marked Z.

## Shapes, fills and masks

- **Alt+S** changes the shape drawn in the box: a box, a cylinder standing upright, or a sphere. The drawing shows its rings.
- **Alt+H** changes the fill: solid, hollow (a shell one block thick), walls (no floor and no ceiling) or edges (a frame).
- **Alt+M** changes the mask: over everything, in the air only (what stands stays), or over blocks only (the air stays air: a hill reclad in another stone).
- **Alt+B** mixes every block of your hotbar, at random, for a ground of stone and gravel or a wall of worn bricks.
- **Alt+A** chooses whether a paste lays its air too, emptying what it covers (an exact copy, the default), or leaves what is there.

Carving and clearing take the shape but always empty the whole of it.

## Blueprints

A blueprint is a build kept in a file of your own, which you can lay in any other world: another of your worlds, or a server where you are an operator.

- Select the build (**Alt** and two clicks), then **Alt+P** opens your blueprints. Type a name and press **Enter**: the selection is saved as it is, blocks turned as they stand, air included. The clipboard does not change.
- In another world, **Alt+P**, then **Place** beside a blueprint: it follows your aim in orange as a paste does, the wheel turns it and a right click lays it, as many times as you like. **Alt+Z** takes it back.
- A blueprint is a file of the folder *blueprints* of the game folder, its name as its file name: copy it to share it with a friend, who puts it in theirs. It is also a saved map, which a pack can place from its folder *maps*.
- Blocks the world you lay it in does not have (those of a pack it lacks) are left empty, and the game names them. Chests are laid empty, and nothing but blocks is kept.

**Delete** asks before removing a blueprint for good.

## Undo and redo

**Alt+Z** takes back your last edit, **Alt+Y** does it again. The server keeps your last 32 edits while you stay in the world; each operator undoes only their own. A large edit is laid over a few seconds: the panel shows how far it has gone, and your next orders wait for it.

## In the chat

- */fill <x1> <y1> <z1> <x2> <y2> <z2> <block> [fill] [shape]* fills the box between two corners: *~* marks your own position, *~3* three blocks from it. *air* clears it. Example: */fill ~ ~-1 ~ ~10 ~-1 ~10 stone*.
- */undo* and */redo* take back and do again, as **Alt+Z** and **Alt+Y**.

See [[guide:commands|commands]] for the others.
