# Evaluation evidence contract

## Data and selection rules

- The runner audits each requested regular season.
- Every requested season must pass its audit for a standard evidence result.
- Each held-out final-test season needs at least 95% xG coverage.
- Development seasons can guide candidate design. Held-out final-test seasons alone decide the recommendation. Pooled results are context only.
- Daily UTC cutoffs prevent same-day leakage.
- A formula, prior, or weight changed after final-test inspection defines a new model version; it cannot reuse those final-test claims.

## Commands and output paths

```sh
mise run publisher-evaluate
```

It reads `data/static-site/records`, and writes `report.json` and `report.md` to `work/publisher-evaluate` only when every season passes its audit and coverage.

For inspection, add `--allow-incomplete`. The report is then marked incomplete, and must not claim to replace the checked-in recommendation. To score a candidate, add it to `CANDIDATES` in [`evaluate.rs`](../../../../publisher/src/evaluate.rs), and pass `--candidates` with `--score-seasons`, which takes development seasons only. `--generated-at` gives a rerun the same bytes.

See [Evaluating the models](../../../../publisher/README.md#evaluating-the-models).

## Evidence replacement checklist

1. Confirm why regeneration is needed, such as after ASA corrected a past season.
2. Run a complete, non-diagnostic evaluation using the intended records.
3. Confirm every audit and final-test coverage threshold.
4. Review Markdown and JSON together: generated timestamp/parameters, audit rows, window labels, metrics, paired comparisons, and selection conclusion must agree.
5. Only if the run is complete and the user requested it, copy both files over `docs/model-evaluation-v1.json` and `docs/model-evaluation-v1.md` together. The Model evaluation page changes with the next build of the program.
