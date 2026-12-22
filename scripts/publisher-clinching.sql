-- Writes what the Go server stored about the current regular season's clinching
-- (the newest qualification and scenario batches) to the file in the parameter
-- @out, for publisher/tests/clinching.rs to compare. scripts/publisher-check runs it.
.bail on
.mode list
.headers off
.once /dev/null
WITH
  season AS (SELECT max(season) AS season FROM games WHERE stage = 'Regular Season'),
  qualification AS (
    SELECT q.id FROM qualification_runs q, season s
    WHERE q.season = s.season AND q.stage = 'Regular Season' AND q.outcome = 'complete'
    ORDER BY q.finished_at DESC, q.id DESC LIMIT 1
  ),
  scenario AS (
    SELECT r.* FROM scenario_runs r, season s
    WHERE r.season = s.season AND r.stage = 'Regular Season' AND r.outcome = 'complete'
    ORDER BY r.finished_at DESC, r.id DESC LIMIT 1
  )
SELECT writefile(@out, json_object(
  'statuses', (
    SELECT json_group_array(json_object(
      'team', team_id,
      'places', top_k,
      'status', status,
      'method', proof_method,
      'reason', reason,
      'ahead', json_object('value', strictly_ahead_value, 'kind', strictly_ahead_kind),
      'level', json_object('value', at_least_level_value, 'kind', at_least_level_kind),
      'no_help', json_object(
        'state', no_help_state,
        'matches', json(no_help_fixture_ids_json),
        'reason', no_help_reason
      )
    ) ORDER BY team_id, top_k)
    FROM qualification_statuses WHERE qualification_run_id = (SELECT id FROM qualification)
  ),
  'slate', (
    SELECT if(slate_state = 'ready', json_object(
      'matches', json(fixture_ids_json),
      'matchday', if(slate_source = 'matchday', matchday, NULL),
      'starts', starts_at_utc,
      'latest', latest_kickoff_utc,
      'cutoff', cutoff_utc
    ), NULL) FROM scenario
  ),
  'opportunities', (
    SELECT json_group_array(json_object(
      'team', team_id,
      'places', top_k,
      'state', opportunity_state,
      'clauses', json(clauses_json),
      'limitation', limitation,
      'total', total_assignments,
      'certified', certified_assignments,
      'unresolved', unresolved_assignments,
      'already_eliminated', json(if(already_eliminated, 'true', 'false')),
      'eliminations', json(elimination_clauses_json)
    ) ORDER BY team_id, top_k)
    FROM scenario_results WHERE scenario_run_id = (SELECT id FROM scenario)
  )
), 0x81A4);
