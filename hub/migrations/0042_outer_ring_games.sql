-- Bombercraft, The Chambers, Overload, Vertigo, The Pit and The Red Line join the network, each
-- with its islet on the outer ring of the lobby: the last version of the network's configuration
-- is published again with those it does not name yet after the others, before the seasons, and
-- so is the draft. A configuration that already names them all is left as it is.
CREATE TEMPORARY TABLE outer_ring_games (ord int, id text, block text);
INSERT INTO outer_ring_games VALUES
        (1, 'bombercraft', E'[[games]]\nid = "bombercraft"\nname = "Bombercraft"\nenabled = true\nmin_players = 1\nmax_players = 8\n\n[games.rewards]\nparticipation = 2\nwin = 10\n\n'),
        (2, 'chambers', E'[[games]]\nid = "chambers"\nname = "The Chambers"\nenabled = true\nmin_players = 1\nmax_players = 8\n\n[games.rewards]\nparticipation = 2\nfinish = 5\nbest_time = 10\n\n'),
        (3, 'overload', E'[[games]]\nid = "overload"\nname = "Overload"\nenabled = true\nmin_players = 1\nmax_players = 8\n\n[games.rewards]\nparticipation = 2\nwin = 10\n\n'),
        (4, 'vertigo', E'[[games]]\nid = "vertigo"\nname = "Vertigo"\nenabled = true\nmin_players = 1\nmax_players = 8\n\n[games.rewards]\nparticipation = 2\nwin = 10\n\n'),
        (5, 'pit', E'[[games]]\nid = "pit"\nname = "The Pit"\nenabled = true\nmin_players = 1\nmax_players = 8\n\n[games.rewards]\nparticipation = 2\nwin = 10\n\n'),
        (6, 'redline', E'[[games]]\nid = "redline"\nname = "The Red Line"\nenabled = true\nmin_players = 1\nmax_players = 8\n\n[games.rewards]\nparticipation = 2\nfinish = 5\nbest_time = 10\n\n');

INSERT INTO network_config_versions (version, content, author, note)
SELECT last.version + 1,
       CASE WHEN last.content LIKE '%[[seasons]]%'
            THEN regexp_replace(last.content, '\[\[seasons\]\]', added.blocks || '[[seasons]]')
            ELSE last.content || E'\n' || added.blocks
       END,
       'hub',
       'Bombercraft, The Chambers, Overload, Vertigo, The Pit and The Red Line added'
FROM network_config_versions AS last
CROSS JOIN LATERAL (
    SELECT string_agg(g.block, '' ORDER BY g.ord) AS blocks
    FROM outer_ring_games AS g
    WHERE last.content NOT LIKE '%"' || g.id || '"%'
) AS added
WHERE last.version = (SELECT max(version) FROM network_config_versions)
  AND added.blocks IS NOT NULL;

UPDATE network_config_draft AS draft
SET content = CASE WHEN draft.content LIKE '%[[seasons]]%'
                   THEN regexp_replace(draft.content, '\[\[seasons\]\]', added.blocks || '[[seasons]]')
                   ELSE draft.content || E'\n' || added.blocks
              END
FROM network_config_draft AS same
CROSS JOIN LATERAL (
    SELECT string_agg(g.block, '' ORDER BY g.ord) AS blocks
    FROM outer_ring_games AS g
    WHERE same.content NOT LIKE '%"' || g.id || '"%'
) AS added
WHERE same.ctid = draft.ctid
  AND added.blocks IS NOT NULL;

DROP TABLE outer_ring_games;
