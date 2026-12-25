---
name: nwsl-forecast-evaluation
description: Safely run, diagnose, review, or update NWSL forecast-model evaluation evidence. Use for backtests, model comparison, incomplete season/xG audits, diagnostic output paths, development versus final-test separation, replacement decisions, or checked-in model-evaluation evidence; do not use for ordinary Forecast Lab behavior or unscoped model changes.
---

# NWSL forecast evaluation

Protect the historical evaluation protocol and its checked-in evidence. Before evaluation work, read [Evaluating the models](../../../publisher/README.md#evaluating-the-models), `docs/forecast-lab-guide.md`, `docs/model-evaluation-v1.md`, and [`publisher/src/evaluate.rs`](../../../publisher/src/evaluate.rs). For missing results or xG, use `nwsl-sync-investigation`.

## Safe workflow

1. State the purpose: diagnostic, candidate-model development, final-test evaluation, or evidence regeneration after an eligible historical correction.
2. Audit every requested season before interpreting scores. A standard evidence run requires every requested season to pass audit and every final-test season to have at least 95% xG coverage.
3. Preserve the split: development seasons may guide candidate design and fixed constants; held-out final-test seasons alone determine whether a candidate replaces the selected model. Pooled results are descriptive only.
4. Preserve daily UTC cutoffs so same-day data cannot train a forecast for another game that day. A model changed after inspecting final-test results is a new version and needs later untouched final-test data to make a new final-test claim.
5. `mise run evaluate-models` writes to `work/evaluate-models`, never to the checked-in evidence. Use `--allow-incomplete` only for diagnostics, and label those incomplete. Do not copy partial results over `docs/model-evaluation-v1.{md,json}`.
6. Replace checked-in evidence only with the owner's approval, after the complete standard run succeeds and the new artifact records the reproducible run. Review both Markdown and JSON for the same result, audit, and selection conclusion.

Use [the evidence contract](references/evidence-contract.md) for command and replacement details.

## Report discipline

Lead with audit eligibility, then development and final-test results separately, then the precommitted selection result. Name excluded/incomplete seasons and diagnostic-only output prominently. Do not let a successful diagnostic or pooled score be represented as a model-selection result.

## The rival model's 2027 trial

`mise run try-rival-model` compares the locked rival with the default on 2027. Never change either model, the trial's rule, or the answers that its test has recorded; see [The rival model in 2027](../../../publisher/README.md#the-rival-model-in-2027). Before the season is over, report it as undecided.

## Scope and safety

The evaluator reads this checkout's records, in `data/static-site/records`, and asks ASA for nothing. Loading or refreshing them with `mise run dev-load-records` does ask ASA, so get explicit authorization first; otherwise diagnose with the records and evidence there are.
