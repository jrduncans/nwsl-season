-- Writes the ASA rows that the Go server got, and what it made of them, for
-- `mise run site-check-sync`.
.bail on
.mode list
.headers off
BEGIN;
.once work/site-go-export/teams.json
SELECT json_group_array(json(raw_json)) FROM teams;
.once work/site-go-export/matches.json
SELECT json_group_array(json_object(
  'asa_match', json(g.raw_json),
  'asa_xg', json(nullif(x.raw_json, '')),
  'asa_penalties', json(nullif(x.penalty_raw_json, '')),
  'season', g.season,
  'stage', g.stage,
  'id', g.asa_game_id,
  'kickoff', g.kickoff_utc,
  'matchday', g.matchday,
  'home', g.home_team_id,
  'away', g.away_team_id,
  'stadium', json_extract(g.raw_json, '$.stadium_id'),
  'status', g.status,
  'home_score', g.home_score,
  'away_score', g.away_score,
  'minutes', g.expanded_minutes,
  'knockout', g.knockout_game,
  'extra_time', g.extra_time,
  'penalties', g.penalties,
  'home_shootout', g.home_penalties,
  'away_shootout', g.away_penalties,
  'updated', g.last_updated_utc,
  'home_xg', x.home_xg,
  'away_xg', x.away_xg,
  'home_xpoints', x.home_xpoints,
  'away_xpoints', x.away_xpoints,
  'home_penalty_xg', x.home_penalty_xg,
  'away_penalty_xg', x.away_penalty_xg,
  'home_penalty_goals', x.home_penalty_goals,
  'away_penalty_goals', x.away_penalty_goals
))
FROM games g LEFT JOIN game_xg x USING (asa_game_id);
COMMIT;
