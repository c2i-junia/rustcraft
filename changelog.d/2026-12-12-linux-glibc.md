---
kind: fix
area: launcher
---
On Linux, the game and the launcher start on more distributions: they ask for glibc 2.39 (Ubuntu
24.04, Debian 13, Fedora 40 and later) instead of 2.43, without which they stopped at once with
"version `GLIBC_2.43' not found".
