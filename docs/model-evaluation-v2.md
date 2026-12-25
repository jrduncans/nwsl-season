# Model evaluation v1

Status: **complete**. Selected model: **xg-poisson-schedule-load-v1**.

Generated: 2026-12-25T02:36:01Z. Simulations: 20,000 iterations per cutoff; 10,000 paired bootstrap resamples.

Git commit: `9861b0f2b9387332005a5d3567681539d198fe41`.

## Data audit

| Season | Window | Included | Completed | xG coverage | Note |
| --- | --- | ---: | ---: | ---: | --- |
| 2016 | held_out | true | 100 | 100.0% | — |
| 2017 | development | true | 120 | 100.0% | — |
| 2018 | held_out | true | 108 | 100.0% | — |
| 2019 | development | true | 108 | 100.0% | — |
| 2021 | held_out | true | 118 | 100.0% | — |
| 2022 | development | true | 132 | 100.0% | — |
| 2023 | held_out | true | 132 | 100.0% | — |
| 2024 | development | true | 182 | 100.0% | — |
| 2025 | held_out | true | 182 | 100.0% | — |
| 2026 | held_out | true | 240 | 100.0% | — |

## Evaluation protocol

Development: 2017, 2019, 2022, 2024. These seasons may guide new candidate model versions and their fixed constants.

Final test: 2016, 2018, 2021, 2023, 2025, 2026. These seasons are held out from model design and alone determine the recommendation.

Pooled results combine both windows for descriptive context only; they never determine the recommendation.

A formula, prior, or weight changed after inspecting the final-test results is a new model version and must wait for new untouched seasons before it can claim a final-test result.

## Summary results

Lower is better for every metric.

### Development results

| Model | Match log loss | Playoff Brier | Shield Brier | Points MAE | Points CRPS | Position MAE | Position RPS |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| Straight-line pace (`straight-line-pace-v1`) | 1.0409 | 0.1274 | 0.0571 | 5.022 | 3.607 | 1.588 | 0.1033 |
| Results Poisson (`results-poisson-home-two-seasons-v1`) | 1.0230 | 0.1232 | 0.0586 | 4.751 | 3.412 | 1.472 | 0.0942 |
| xG Poisson (recent form) (`xg-poisson-recent-form-v1`) | 1.0169 | 0.1100 | 0.0509 | 4.843 | 3.462 | 1.463 | 0.0913 |
| xG Poisson (schedule load) (`xg-poisson-schedule-load-v1`) | 1.0119 | 0.1096 | 0.0505 | 4.774 | 3.401 | 1.450 | 0.0902 |

### Final-test results

| Model | Match log loss | Playoff Brier | Shield Brier | Points MAE | Points CRPS | Position MAE | Position RPS |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| Straight-line pace (`straight-line-pace-v1`) | 1.0564 | 0.1191 | 0.0442 | 4.581 | 3.304 | 1.691 | 0.1019 |
| Results Poisson (`results-poisson-home-two-seasons-v1`) | 1.0437 | 0.1231 | 0.0456 | 4.655 | 3.344 | 1.722 | 0.1043 |
| xG Poisson (recent form) (`xg-poisson-recent-form-v1`) | 1.0334 | 0.1201 | 0.0409 | 4.481 | 3.176 | 1.619 | 0.0958 |
| xG Poisson (schedule load) (`xg-poisson-schedule-load-v1`) | 1.0286 | 0.1196 | 0.0421 | 4.406 | 3.115 | 1.593 | 0.0950 |

### Pooled results (descriptive only)

| Model | Match log loss | Playoff Brier | Shield Brier | Points MAE | Points CRPS | Position MAE | Position RPS |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| Straight-line pace (`straight-line-pace-v1`) | 1.0505 | 0.1223 | 0.0491 | 4.750 | 3.420 | 1.651 | 0.1024 |
| Results Poisson (`results-poisson-home-two-seasons-v1`) | 1.0358 | 0.1231 | 0.0506 | 4.692 | 3.370 | 1.626 | 0.1004 |
| xG Poisson (recent form) (`xg-poisson-recent-form-v1`) | 1.0271 | 0.1162 | 0.0448 | 4.620 | 3.286 | 1.559 | 0.0941 |
| xG Poisson (schedule load) (`xg-poisson-schedule-load-v1`) | 1.0223 | 0.1157 | 0.0454 | 4.547 | 3.225 | 1.538 | 0.0932 |

## Paired final-test comparisons

Differences are candidate minus incumbent; negative values favor the candidate.

| Candidate | Metric | Difference | 95% interval | Date blocks |
| --- | --- | ---: | ---: | ---: |
| `straight-line-pace-v1` | match_log_loss | +0.0277 | [+0.0132, +0.0417] | 379 |
| `straight-line-pace-v1` | playoff_brier | -0.0005 | [-0.0028, +0.0018] | 379 |
| `straight-line-pace-v1` | shield_brier | +0.0020 | [+0.0006, +0.0034] | 379 |
| `straight-line-pace-v1` | points_crps | +0.1881 | [+0.1553, +0.2213] | 379 |
| `straight-line-pace-v1` | position_rps | +0.0068 | [+0.0057, +0.0080] | 379 |
| `results-poisson-home-two-seasons-v1` | match_log_loss | +0.0151 | [+0.0026, +0.0275] | 379 |
| `results-poisson-home-two-seasons-v1` | playoff_brier | +0.0035 | [+0.0012, +0.0060] | 379 |
| `results-poisson-home-two-seasons-v1` | shield_brier | +0.0035 | [+0.0023, +0.0047] | 379 |
| `results-poisson-home-two-seasons-v1` | points_crps | +0.2282 | [+0.1931, +0.2639] | 379 |
| `results-poisson-home-two-seasons-v1` | position_rps | +0.0093 | [+0.0081, +0.0105] | 379 |
| `xg-poisson-recent-form-v1` | match_log_loss | +0.0048 | [+0.0007, +0.0088] | 379 |
| `xg-poisson-recent-form-v1` | playoff_brier | +0.0005 | [-0.0000, +0.0010] | 379 |
| `xg-poisson-recent-form-v1` | shield_brier | -0.0012 | [-0.0017, -0.0008] | 379 |
| `xg-poisson-recent-form-v1` | points_crps | +0.0609 | [+0.0467, +0.0753] | 379 |
| `xg-poisson-recent-form-v1` | position_rps | +0.0007 | [+0.0005, +0.0010] | 379 |

The JSON artifact is the machine-readable source for all development/final-test stage buckets and fixed-decile calibration tables.

## Selection

No candidate met the precommitted replacement rule, so `xg-poisson-schedule-load-v1` remains selected.

- `straight-line-pace-v1` did not qualify: evaluation-only reference model; excluded from selection.
- `results-poisson-home-two-seasons-v1` did not qualify: points CRPS was not better in all final-test seasons but one; final-test match log loss could be worse by 0.010 or more; Shield Brier guardrail failed.
- `xg-poisson-recent-form-v1` did not qualify: points CRPS was not better in all final-test seasons but one.

## Limitations

- Historical ASA xG contains currently published or corrected values, not a reconstruction of when each value was first available.
- Historical kickoffs use the currently cached or corrected schedule, not an as-of reconstruction; a retrospective reschedule can reveal schedule knowledge that was unavailable at the cutoff.
- Daily UTC cutoffs prevent games on the same date from training one another.
