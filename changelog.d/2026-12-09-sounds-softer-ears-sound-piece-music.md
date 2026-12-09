---
kind: fix
area: audio
---
The sounds are softer on the ears: every sound and piece of music is mastered again with headroom (its peaks at -6 dB at most, the music's at -3, where they reached -1) and to the level of its family (effects about -24 LUFS on their loudest moment, creatures -26, the interface -30, the rain, the wind and the other ambiences -30 integrated, the music -23 integrated, where they went from -11 to -27), keeping half of the difference each was designed with. The chitters, chimes, clicks and metal that were mostly in 2-5 kHz, where the ear is the most sensitive, have that band cut by 3 to 6 dB, and those still mostly there (a gnawer's chitter, a shardling's chime) play up to 5 dB softer; creatures, armour and spells lose their hiss above 11 kHz. Six variants of each footstep, of each blow mining a block and of each block placed (were 4, 3 and 1), and four grunts of the player hurt (was 1). `scripts/audio_lint.py` (`just audio-lint`) checks them.
