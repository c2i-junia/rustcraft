-- Bed Wars (`bedwars`) takes 16 players, eight teams of two or four of four, where it took 8:
-- the last version of the network's configuration is published again with its `max_players` at
-- 16, and the draft too. A configuration whose Bed Wars takes another count (an operator's
-- choice) is left as it is, and so is one without Bed Wars.
INSERT INTO network_config_versions (version, content, author, note)
SELECT version + 1,
       regexp_replace(content, E'(id = "bedwars"\n(?:[a-z_]+ = [^\n]*\n)*max_players = )8\n',
                      E'\\116\n'),
       'hub',
       'Bed Wars takes 16 players'
FROM network_config_versions
WHERE version = (SELECT max(version) FROM network_config_versions)
  AND content ~ E'id = "bedwars"\n(?:[a-z_]+ = [^\n]*\n)*max_players = 8\n';

UPDATE network_config_draft
SET content = regexp_replace(content, E'(id = "bedwars"\n(?:[a-z_]+ = [^\n]*\n)*max_players = )8\n',
                             E'\\116\n')
WHERE content ~ E'id = "bedwars"\n(?:[a-z_]+ = [^\n]*\n)*max_players = 8\n';
