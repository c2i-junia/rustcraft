---
kind: feature
area: hub
---
Hub operators: the hub has a friends API (/v1/friends: requests, blocks, settings, where each friend is, invites to play, and joining a friend without a code on the official network, in a hosted world or through the relay), in a new migration (0033_friends) applied at start; hub/README.md (Friends) lists the routes. Joining a hosted world through the invite of its owner or an operator makes the player a member, written to the log as realm_member_invited. The web admin's page of a player has a Friends panel: how many friends, requests sent and received, and players blocked it has, how many accounts blocked it, and its settings (takes requests, appears offline); an admin also sees those players by name, each a link to their page, a moderator the counts only (GET /v1/admin/accounts/\<id> answers them in friends).
