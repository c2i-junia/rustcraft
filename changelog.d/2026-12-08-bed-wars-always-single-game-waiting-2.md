---
kind: fix
area: bedwars
---
Bed Wars is always a single game: its waiting room no longer offers Match (best of 3 or 5). A new option of its waiting room, Players per team, plays one per team (each player its base, 4 players at most) or two per team (8 at most, the default); the bots fill the round to that size. A player left alone in a team (three, five or seven players, two per team) plays with no head start on their forge. Mods: a mini-game of the kit may leave Match out (Game::has_series) and let an option change its settings, as the players a round takes (Game::settings_with); a choice the players waiting do not fit in is refused.
