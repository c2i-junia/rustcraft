The version two peers compare is the hash of the names of the files of this folder
(`PROTOCOL_HASH`), no longer the number alone: netcode is given the hash as its protocol id, by the
game, its servers and the connect tokens of the hub, and a status reply carries the hash folded to
its two spare bytes (`StatusReply::tag`) after the number.
