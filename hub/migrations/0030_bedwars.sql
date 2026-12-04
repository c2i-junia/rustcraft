-- The Hearths (`hearths`) are replaced by Bed Wars (`bedwars`): the last version of the
-- network's configuration that still names them is published again with the new game in their
-- place, and so is the draft. Past rounds, trophies and challenges of The Hearths stay as they
-- were.
INSERT INTO network_config_versions (version, content, author, note)
SELECT version + 1,
       replace(replace(content, '"hearths"', '"bedwars"'), '"The Hearths"', '"Bed Wars"'),
       'hub',
       'The Hearths replaced by Bed Wars'
FROM network_config_versions
WHERE version = (SELECT max(version) FROM network_config_versions)
  AND content LIKE '%"hearths"%';

UPDATE network_config_draft
SET content = replace(replace(content, '"hearths"', '"bedwars"'), '"The Hearths"', '"Bed Wars"')
WHERE content LIKE '%"hearths"%';
