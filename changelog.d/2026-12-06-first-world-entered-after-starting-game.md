---
kind: feature
area: world
---
The first world entered after starting the game shows in a sixth of a second after its terrain is ready, where it waited about a second more under the loading card (1.1 s with the shaders at Ultra, 1 s with the default graphics): the renderer now makes what the world is drawn with (the pipelines of the terrain, the water, the sky, the clouds, the haze and the shadows) while you are in the menus, in about two seconds after the game starts, and again after a change of the shaders, the shadows, the anti-aliasing or the render scale. The game also does less when you click Play and when you enter the world: the textures and the materials are made once, at launch; the interface of the game, the seas of the Veil and the render scale are set up under the loading card, no longer in a frame of about a quarter of a second as the world showed. Entering a world again takes 0.15 s instead of 0.24 s.
