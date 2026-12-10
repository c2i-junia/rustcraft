# Install the game

You can download the game for **Windows** and **Linux** from the [Releases page](https://github.com/c2i-junia/rustcraft/releases) of the GitHub repository.

Once downloaded, extract the archive for your operating system. Run `bin/rustcraft` (`bin\rustcraft.exe` on Windows); `bin/rustcraft-server` is the dedicated server. Keep the `data` folder next to `bin`. `SHA256SUMS.txt` of a release holds the checksums of the archives.

On Linux, the game needs a GPU driver with Vulkan.

## The nightly

The [nightly](https://github.com/c2i-junia/rustcraft/releases/tag/nightly) is the game as it is being
made, built again each night something changed and its tests passed:

- [Linux](https://github.com/c2i-junia/rustcraft/releases/download/nightly/rustcraft-nightly-linux-x86_64.tar.gz)
- [Windows](https://github.com/c2i-junia/rustcraft/releases/download/nightly/rustcraft-nightly-windows-x86_64.zip)

These links always give the last one. It has the next version's changes early, and its bugs: the page
of the nightly lists the newest changes, and the main menu says which one you play
(`v0.27.0-nightly.20261210`). It uses the same game folder as the stable game: copy the worlds you
care for first ([Saves](./saves.md)), since an older version may not open a world played in a newer
one. To play with a friend, both of you need the same version, and so does the server
([its image](./run-a-server.md) has a `:nightly` too).

## Updating

A new version is a new archive: extract it over the old folder, or beside it. The worlds and the
settings are not in that folder but in the game folder ([Saves](./saves.md)), so they stay.
A server and the players who join it need the same version.

To build the game from its sources instead, see [Build the game](../tutorials/first-build.md).
