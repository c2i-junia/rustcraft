# Install the game

You can download the game for **Windows** and **Linux** from the [Releases page](https://github.com/c2i-junia/rustcraft/releases) of the GitHub repository.

Once downloaded, extract the archive for your operating system. Run `bin/rustcraft` (`bin\rustcraft.exe` on Windows); `bin/rustcraft-server` is the dedicated server. Keep the `data` folder next to `bin`. `SHA256SUMS.txt` of a release holds the checksums of the archives.

On Linux, the game needs a GPU driver with Vulkan.

## Arch Linux

There are 2 [AUR](https://aur.archlinux.org) packages available for rustcraft:

- [rustcraft](https://aur.archlinux.org/packages/rustcraft): The latest release built from source
- [rustcraft-bin](https://aur.archlinux.org/packages/rustcraft-bin): The latest release pre-built

You can install them using your preferred [AUR helper](https://wiki.archlinux.org/title/AUR_helpers), e.g. `paru`:
```bash
paru -S rustcraft
```


## Updating

A new version is a new archive: extract it over the old folder, or beside it. The worlds and the
settings are not in that folder but in the game folder ([Saves](./saves.md)), so they stay.
A server and the players who join it need the same version.

To build the game from its sources instead, see [Build the game](../tutorials/first-build.md).
