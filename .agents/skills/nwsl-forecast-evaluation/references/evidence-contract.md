# Evaluation evidence contract

## Data and selection rules

- The runner audits each requested regular season.
- Every requested season must pass its audit, with xG for at least 95% of its matches.
- To compare models, each season is scored with the settings that did best in the others. Seasons count the same. The page's chart (`stages` in the JSON) has the site's settings, and never decides the default.
- Daily cutoffs, at 10:00 UTC, prevent same-day leakage.
- [Evaluating the models](../../../../publisher/README.md#evaluating-the-models) has the rule for replacing the default.

## Commands and output paths

```sh
mise run evaluate-models
```

It reads `data/static-site/records`, and writes `report.json` and `report.md` to `work/evaluate-models` only when every season passes its audit and coverage.

For inspection, add `--allow-incomplete`. The report is then marked incomplete, and must not claim to replace the checked-in recommendation. To try one model, pass `--models`, which also leaves the report incomplete. `--generated-at` gives a rerun the same bytes.

See [Evaluating the models](../../../../publisher/README.md#evaluating-the-models).

## Evidence replacement checklist

1. Confirm why regeneration is needed, such as after ASA corrected a past season.
2. Run a complete, non-diagnostic evaluation using the intended records.
3. Confirm every audit and its xG coverage.
4. Review Markdown and JSON together: generated timestamp/parameters, audit rows, scores, settings, comparisons, and recommendation must agree.
5. Only if the run is complete and the user requested it, copy both files over `docs/model-evaluation-v2.json` and `docs/model-evaluation-v2.md` together. The Model evaluation page changes with the next build of the program.
