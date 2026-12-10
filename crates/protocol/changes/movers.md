Movers: `PlayerFrameInput` carries `sim_tick`, the realtime tick of the server the client simulated
the input at, which the server takes within a few ticks of its own; and the feature
`rustcraft:movers` (`MoversMessage`) sends the movers of the world, groups of blocks off the grid
gliding along paths announced ahead, whole on joining and then as they change.
