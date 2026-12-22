-- Writes the ASA rows that the Go server got, for `mise run publisher-check-sync`.
-- scripts/publisher-records.sql writes what it made of them.
.bail on
.mode list
.headers off
BEGIN;
.once work/publisher-go-export/teams.json
SELECT json_group_array(json(raw_json)) FROM teams;
.once work/publisher-go-export/matches.json
SELECT json_group_array(json_object(
  'season', g.season,
  'stage', g.stage,
  'match', json(g.raw_json),
  'xg', json(nullif(x.raw_json, '')),
  'penalties', json(nullif(x.penalty_raw_json, ''))
))
FROM games g LEFT JOIN game_xg x USING (asa_game_id);
COMMIT;
