-- The Front, Firebrand and Rail Rush are gone from the game: their packs no longer exist. A
-- configuration of the network that still lists them gets them taken out, as a version of its
-- own (a version is never changed), and so does the draft. The games are written as
-- `Catalogue::to_toml` writes them: each a `[[games]]` table, its `id` first, up to the next
-- `[[games]]`, `[[seasons]]` or `[[whims]]`. The `{1,1}?` around the whole keeps the match from
-- taking more than one table: the alternation would otherwise make Postgres match as far as it can.
WITH latest AS (
    SELECT version, content FROM network_config_versions ORDER BY version DESC LIMIT 1
), pruned AS (
    SELECT version, content, regexp_replace(
        content,
        '(?:\[\[games\]\]\nid = "(?:front|firebrand|rail)"\n.*?(?=\[\[(?:games|seasons|whims)\]\]|$)){1,1}?',
        '',
        'g'
    ) AS fresh
    FROM latest
)
INSERT INTO network_config_versions (version, content, author, note)
SELECT version + 1, fresh, 'hub', 'The Front, Firebrand and Rail Rush removed'
FROM pruned
WHERE fresh <> content;

UPDATE network_config_draft SET content = regexp_replace(
    content,
    '(?:\[\[games\]\]\nid = "(?:front|firebrand|rail)"\n.*?(?=\[\[(?:games|seasons|whims)\]\]|$)){1,1}?',
    '',
    'g'
);
