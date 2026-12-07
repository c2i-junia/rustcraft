-- Trapline (`trapline`) is gone from the network: its pack no longer exists. A configuration of
-- the network that still lists it gets it taken out, as a version of its own (a version is never
-- changed), and so does the draft, as `0029_network_prune_games.sql` did for the games removed
-- before it. Past rounds, bests, trophies and challenges of Trapline stay in the database as they
-- were: the hub shows only those of the games of its catalogue.
WITH latest AS (
    SELECT version, content FROM network_config_versions ORDER BY version DESC LIMIT 1
), pruned AS (
    SELECT version, content, regexp_replace(
        content,
        '(?:\[\[games\]\]\nid = "trapline"\n.*?(?=\[\[(?:games|seasons|whims)\]\]|$)){1,1}?',
        '',
        'g'
    ) AS fresh
    FROM latest
)
INSERT INTO network_config_versions (version, content, author, note)
SELECT version + 1, fresh, 'hub', 'Trapline removed'
FROM pruned
WHERE fresh <> content;

UPDATE network_config_draft SET content = regexp_replace(
    content,
    '(?:\[\[games\]\]\nid = "trapline"\n.*?(?=\[\[(?:games|seasons|whims)\]\]|$)){1,1}?',
    '',
    'g'
);
