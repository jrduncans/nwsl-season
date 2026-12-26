---
name: nwsl-forecast-evaluation
description: Safely run, diagnose, review, or update NWSL forecast-model evaluation evidence. Use for backtests, model comparison, incomplete season/xG audits, diagnostic output paths, replacement decisions, or checked-in model-evaluation evidence; do not use for ordinary the forecast behavior or unscoped model changes.
---

# NWSL forecast evaluation

Protect the historical evaluation protocol and its checked-in evidence. Before evaluation work, read [Evaluating the models](../../../publisher/README.md#evaluating-the-models), `docs/forecast-lab-guide.md`, `docs/model-evaluation-v2.md`, and [`publisher/src/evaluate.rs`](../../../publisher/src/evaluate.rs). For missing results or xG, use `nwsl-sync-investigation`.

## Safe workflow

1. State the purpose: diagnostic, trying a model, or replacing the evidence.
2. Audit every requested season before interpreting scores. Evidence needs every season to pass its audit, with xG for at least 95% of its matches.
3. Score each season with settings chosen from the others, never with settings that it helped to choose. `--no-tuning` breaks this, so it is only for diagnostics.
4. Preserve the daily cutoffs, at 10:00 UTC, so same-day data cannot train a forecast for another game that day.
5. `mise run evaluate-models` writes to `work/evaluate-models`, never to the checked-in evidence. Use `--allow-incomplete` only for diagnostics, and label those incomplete. Do not copy partial results over `docs/model-evaluation-v2.{md,json}`.
6. Replace checked-in evidence only with the owner's approval, after the complete standard run succeeds and the new artifact records the reproducible run. Review both Markdown and JSON for the same result.
7. A model that passes is a recommendation. Changing the site's default is the owner's decision.

Use [the evidence contract](references/evidence-contract.md) for command and replacement details.

## Report discipline

Lead with audit eligibility, then the average over the seasons with its standard error, how many seasons agree, and the recommendation. Say how many models or settings were tried, because more tries give luck more chances. Name excluded seasons and diagnostic-only output prominently.

## Scope and safety

The evaluator reads this checkout's records, in `data/static-site/records`, and asks ASA for nothing. Loading or refreshing them with `mise run dev-load-records` does ask ASA, so get explicit authorization first; otherwise diagnose with the records and evidence there are.
