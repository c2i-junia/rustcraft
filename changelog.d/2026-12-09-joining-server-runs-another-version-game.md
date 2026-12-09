---
kind: fix
area: network
---
Joining a server that runs another version of the game under the same protocol number no longer waits 10 seconds and then says "Cannot reach … No answer": the game sees at once that it cannot read the server's answer and says that the server and the game are not the same version of Rustcraft, and that the game must be updated to the server's.
