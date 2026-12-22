-- Writes the publisher's records (publisher/src/records.rs) from what the Go server
-- stored, into the folder in the parameter @records. It reads the columns, not
-- ASA's rows: a season sandbox resets matches in the columns only.
.bail on
.mode list
.headers off
BEGIN;
.once /dev/null
SELECT writefile(@records || '/teams.json', json_group_object(asa_team_id, json_object(
  'name', name,
  'short_name', short_name,
  'code', abbreviation
)), 0x81A4) FROM teams;
.once /dev/null
SELECT writefile(
  @records || '/' || season || '/' || CASE stage
    WHEN 'Regular Season' THEN 'regular-season'
    WHEN 'Playoffs' THEN 'playoffs'
    WHEN 'NWSL Challenge Cup Group Stage' THEN 'challenge-cup-group-stage'
    WHEN 'NWSL Challenge Cup Knockout Round' THEN 'challenge-cup-knockout-round'
    WHEN 'NWSL Challenge Cup Final' THEN 'challenge-cup-final'
    ELSE stage
  END || '.json',
  json_object('changed', max(synced_at), 'matches', json_group_array(json(match) ORDER BY kickoff_utc, asa_game_id)),
  0x81A4)
FROM (
  SELECT g.season, g.stage, g.synced_at, g.kickoff_utc, g.asa_game_id, json_object(
    'id', g.asa_game_id,
    'kickoff', replace(replace(g.kickoff_utc, ' UTC', 'Z'), ' ', 'T'),
    'matchday', g.matchday,
    'home', g.home_team_id,
    'away', g.away_team_id,
    -- Not in any column.
    'stadium', json_extract(g.raw_json, '$.stadium_id'),
    'status', g.status,
    'score', if(g.home_score + g.away_score IS NOT NULL, json_array(g.home_score, g.away_score), NULL),
    'minutes', g.expanded_minutes,
    'knockout', json(if(g.knockout_game, 'true', 'false')),
    'extra_time', json(CASE g.extra_time WHEN 1 THEN 'true' WHEN 0 THEN 'false' END),
    'penalties', json(CASE g.penalties WHEN 1 THEN 'true' WHEN 0 THEN 'false' END),
    'shootout', if(g.home_penalties + g.away_penalties IS NOT NULL, json_array(g.home_penalties, g.away_penalties), NULL),
    'asa_updated', replace(replace(nullif(g.last_updated_utc, ''), ' UTC', 'Z'), ' ', 'T'),
    -- Some sandboxes still have the xG of matches they reset.
    'xg', if(g.status = 'FullTime' AND x.home_xg + x.away_xg IS NOT NULL, json_object(
      'all', json_array(x.home_xg, x.away_xg),
      'points', if(x.home_xpoints + x.away_xpoints IS NOT NULL, json_array(x.home_xpoints, x.away_xpoints), NULL),
      'penalty', if(x.home_penalty_xg + x.away_penalty_xg IS NOT NULL, json_object(
        'xg', json_array(x.home_penalty_xg, x.away_penalty_xg),
        'goals', json_array(x.home_penalty_goals, x.away_penalty_goals)
      ), NULL)
    ), NULL)
  ) AS match
  FROM games g LEFT JOIN game_xg x USING (asa_game_id)
)
GROUP BY season, stage;
COMMIT;
