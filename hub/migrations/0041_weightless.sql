-- The Room Without Up (`weightless`) joins the network: the last version of the network's
-- configuration is published again with the game after the others, before the seasons, and so is
-- the draft. A configuration that already names it is left as it is.
INSERT INTO network_config_versions (version, content, author, note)
SELECT version + 1,
       CASE WHEN content LIKE '%[[seasons]]%'
            THEN regexp_replace(content, '\[\[seasons\]\]',
                                E'[[games]]\nid = "weightless"\nname = "The Room Without Up"\nenabled = true\nmin_players = 2\nmax_players = 8\n\n[games.rewards]\nparticipation = 2\nwin = 10\n\n[[seasons]]')
            ELSE content || E'\n' || E'[[games]]\nid = "weightless"\nname = "The Room Without Up"\nenabled = true\nmin_players = 2\nmax_players = 8\n\n[games.rewards]\nparticipation = 2\nwin = 10\n'
       END,
       'hub',
       'The Room Without Up added'
FROM network_config_versions
WHERE version = (SELECT max(version) FROM network_config_versions)
  AND content NOT LIKE '%"weightless"%';

UPDATE network_config_draft
SET content = CASE WHEN content LIKE '%[[seasons]]%'
                   THEN regexp_replace(content, '\[\[seasons\]\]',
                                       E'[[games]]\nid = "weightless"\nname = "The Room Without Up"\nenabled = true\nmin_players = 2\nmax_players = 8\n\n[games.rewards]\nparticipation = 2\nwin = 10\n\n[[seasons]]')
                   ELSE content || E'\n' || E'[[games]]\nid = "weightless"\nname = "The Room Without Up"\nenabled = true\nmin_players = 2\nmax_players = 8\n\n[games.rewards]\nparticipation = 2\nwin = 10\n'
              END
WHERE content NOT LIKE '%"weightless"%';
