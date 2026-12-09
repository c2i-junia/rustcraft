---
kind: fix
area: official-network
---
Joining a server no longer ends now and then on "Cannot reach" when one network packet is lost as the connection opens: the official lobby, woken for you, could answer and still leave the game waiting until it gave up, and "Try again" then worked. A server resends its welcome slowly enough again for the connection to recover from the lost packet.
