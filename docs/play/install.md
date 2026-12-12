# Install the game

## The launcher

The Rustcraft Launcher installs the game for you and keeps it up to date:

- [Linux](https://github.com/rustcraft-dev/rustcraft/releases/download/nightly-builds/rustcraft-launcher-linux-x86_64)
  (make it executable: `chmod +x rustcraft-launcher-linux-x86_64`)
- [Windows](https://github.com/rustcraft-dev/rustcraft/releases/download/nightly-builds/rustcraft-launcher-windows-x86_64.exe)

It installs the stable releases and the nightlies of the last 14 days, checks each download (SHA-256),
and keeps several versions side by side. An installation is a version (the newest stable, the newest
nightly, a fixed one, or the one the official server speaks) and a folder of worlds: the Stable
installation uses the game's own folder, so a player who had the game keeps their worlds, and the
others have a folder of their own unless told to share one. Before a version opens worlds saved by
an older one, it offers to back them up. Account, keys, video, sound and skin are shared between the
installations. After a crash it shows the end of the log, relaunches, or plays the version before.
It updates itself. Its own files are in `~/.local/share/rustcraft-launcher`
(`%APPDATA%\rustcraft-launcher` on Windows).

## By hand

You can download the game for **Windows** and **Linux** from the [Releases page](https://github.com/rustcraft-dev/rustcraft/releases) of the GitHub repository.

Once downloaded, extract the archive for your operating system. Run `bin/rustcraft` (`bin\rustcraft.exe` on Windows); `bin/rustcraft-server` is the dedicated server. Keep the `data` folder next to `bin`. `SHA256SUMS.txt` of a release holds the checksums of the archives.

On Linux, the game and the launcher need glibc 2.39 or newer (Ubuntu 24.04, Debian 13, Fedora 40 and
later; `ldd --version` prints it), and the game a GPU driver with Vulkan.

## The nightly

The [nightly](https://github.com/rustcraft-dev/rustcraft/releases/tag/nightly) is the game as it is being
made, built again each night something changed and its tests passed:

- [Linux](https://github.com/rustcraft-dev/rustcraft/releases/download/nightly/rustcraft-nightly-linux-x86_64.tar.gz)
- [Windows](https://github.com/rustcraft-dev/rustcraft/releases/download/nightly/rustcraft-nightly-windows-x86_64.zip)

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
