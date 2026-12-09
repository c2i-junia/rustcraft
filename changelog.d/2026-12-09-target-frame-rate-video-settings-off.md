---
kind: perf
area: graphics
---
Target frame rate (Video settings: Off, 30, 45, 60, 90, 120): when set, the game automatically steps down visual settings (MSAA, render scale, clouds, effects, shaders, render distance, shadows) until the frame rate holds the target, and gently restores them when headroom returns, without overwriting the settings saved in video.ron; the debug overlay (F3) shows the active step and what is lowered.
