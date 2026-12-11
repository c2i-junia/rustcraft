---
kind: fix
area: ui
---
The interface no longer changes size when a video setting is changed in game. It happened when the world stopped being drawn under 100 % of the render scale, whether you raised the scale yourself or the target frame rate had lowered it: the interface then kept the size of the smaller picture until you sprinted, zoomed or resized the window.
