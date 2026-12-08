-- Skyblock (`skyblock`) joins the network: the last version of the network's configuration is
-- published again with the game after the others, before the seasons, and so is the draft. A
-- configuration that already names it is left as it is.
INSERT INTO network_config_versions (version, content, author, note)
SELECT version + 1,
       CASE WHEN content LIKE '%[[seasons]]%'
            THEN regexp_replace(content, '\[\[seasons\]\]',
                                E'[[games]]\nid = "skyblock"\nname = "Skyblock"\nenabled = true\nmin_players = 1\nmax_players = 8\n\n[games.rewards]\nparticipation = 2\nwin = 10\n\n[[seasons]]')
            ELSE content || E'\n[[games]]\nid = "skyblock"\nname = "Skyblock"\nenabled = true\nmin_players = 1\nmax_players = 8\n\n[games.rewards]\nparticipation = 2\nwin = 10\n'
       END,
       'hub',
       'Skyblock added'
FROM network_config_versions
WHERE version = (SELECT max(version) FROM network_config_versions)
  AND content NOT LIKE '%"skyblock"%';

UPDATE network_config_draft
SET content = CASE WHEN content LIKE '%[[seasons]]%'
                   THEN regexp_replace(content, '\[\[seasons\]\]',
                                       E'[[games]]\nid = "skyblock"\nname = "Skyblock"\nenabled = true\nmin_players = 1\nmax_players = 8\n\n[games.rewards]\nparticipation = 2\nwin = 10\n\n[[seasons]]')
                   ELSE content || E'\n[[games]]\nid = "skyblock"\nname = "Skyblock"\nenabled = true\nmin_players = 1\nmax_players = 8\n\n[games.rewards]\nparticipation = 2\nwin = 10\n'
              END
WHERE content NOT LIKE '%"skyblock"%';
