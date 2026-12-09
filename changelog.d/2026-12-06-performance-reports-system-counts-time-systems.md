---
kind: fix
area: game
---
Performance reports: a system no longer counts the time of the systems run while it waited on a pool of threads, which could make a system look up to twice as long as it was. Each span of a report now times its own work only. Reports written before this change are not comparable system by system.
