---
kind: fix
area: network
---
Moves hold up at a low frame rate (netcode v2): at 10 to 15 fps, or through a frame that stalls, the server no longer makes up the first moves of each frame with the keys held before and drops yours, which took back a step or a jump just pressed, or a walk through a portal, the camera left turned the other way. Frames a little over 100 ms keep their time, the time a stall ran over is played first as the server played it, your moves get back ahead of the server's ticks within a few frames when some came late, and the server keeps a cushion against the lowest its queue of your moves falls. Walking through a portal, the steps of the frame after it go the way you came out.
