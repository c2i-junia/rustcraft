# Accounts

An account lives on a hub, `https://hub.rustcraft.dev` by default. It gives you a name no one
else can use on the servers that ask for accounts, and it is what the worlds of the hub know you
by. You do not need one to play alone or on a server that takes anyone.

The name button under the version on the main menu opens the Account dialog:

- **Create account**: a username of 3 to 20 characters and a password of at least 10 (typed
  hidden). The hub then shows a **recovery code, once**: write it down. It is the only way back
  into the account if you forget the password.
- **Log in** with them, on this computer or another; a session lasts 90 days after its last use.
- **Recover account**: your username, the recovery code and a new password. This ends the
  other sessions of the account and gives you a new recovery code.
- **Log out**, and **Play offline as...**, which only changes the name you play under without an
  account.

The game keeps your session in `account.ron` of the game folder, and asks the hub for a
certificate of your game, good for 7 days, that servers check without calling the hub; it renews
it in the background. A server that asks for accounts (`--auth hub`) takes you under your
account's name. A server that takes anyone (`--auth offline`) knows you by your account while you
are logged in and by your name while you are not: there you are two players, each with its own
inventory and position. Your solo worlds know you by the name you play under (the account's
while logged in), never by the account. The hub keeps your username, a hash of your password and
of the recovery code, and when you signed up or logged in, with no address (it counts sign-ups per address, but stores
only a keyed hash). Too many sign-ups or failed logins from one address in a short while are
refused for a time.

How a server takes accounts (`--auth hub`) is in [Run a server](./run-a-server.md#accounts-on-a-server).
