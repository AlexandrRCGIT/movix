-- Read-only. Run against catalog.sqlite after a completed check.
WITH material AS (
  SELECT source, data FROM collector_material
  WHERE misses < 2 AND json_extract(data, '$.available')
), episodes AS (
  SELECT m.source, json_extract(m.data,'$.material_id') AS material,
         json_extract(s.value,'$.label') AS season, json_extract(e.value,'$.label') AS label,
         json_extract(e.value,'$.available') AS available
  FROM material m, json_each(m.data,'$.seasons') s, json_each(s.value,'$.episodes') e
)
SELECT m.source, count(*) AS materials,
       count(DISTINCT json_extract(m.data,'$.translation.id')) AS translation_ids,
       (SELECT count(*) FROM episodes e WHERE e.source=m.source) AS listed_episodes,
       (SELECT count(*) FROM episodes e WHERE e.source=m.source AND e.available) AS playable_episodes,
       count(*) FILTER (WHERE json_extract(m.data,'$.poster') IS NULL) AS missing_posters,
       count(*) FILTER (WHERE json_extract(m.data,'$.synopsis') IS NULL) AS missing_descriptions,
       (SELECT count(*) FROM (
          SELECT 1 FROM episodes e WHERE e.source=m.source GROUP BY material,season,label HAVING count(*)>1
       )) AS duplicate_episode_labels
FROM material m GROUP BY m.source ORDER BY m.source;
