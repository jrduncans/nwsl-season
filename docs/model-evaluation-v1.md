# Model evaluation v1

Status: **complete**. Selected model: **xg-poisson-schedule-load-v1**.

Generated: 2026-12-23T00:53:19Z. Simulations: 20,000 iterations per cutoff; 10,000 paired bootstrap resamples.

Git commit: `c0db8609019a5d3952e88c0b84b9fa45fc11721b`.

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

## Evaluation protocol

Development: 2017, 2019, 2022, 2024. These seasons may guide new candidate model versions and their fixed constants.

Final test: 2016, 2018, 2021, 2023, 2025. These seasons are held out from model design and alone determine the recommendation.

Pooled results combine both windows for descriptive context only; they never determine the recommendation.

A formula, prior, or weight changed after inspecting the final-test results is a new model version and must wait for new untouched seasons before it can claim a final-test result.

## Summary results

Lower is better for every metric.

### Development results

| Model | Match log loss | Playoff Brier | Shield Brier | Points MAE | Points CRPS | Position MAE | Position RPS |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| Straight-line pace (`straight-line-pace-v1`) | 1.0409 | 0.1274 | 0.0571 | 5.022 | 3.607 | 1.588 | 0.1033 |
| Current pace (`current-pace-v1`) | 1.0365 | 0.1252 | 0.0582 | 5.033 | 3.625 | 1.581 | 0.1026 |
| Results Poisson (`results-poisson-home-two-seasons-v1`) | 1.0230 | 0.1232 | 0.0586 | 4.751 | 3.412 | 1.472 | 0.0942 |
| xG Poisson (`xg-poisson-home-two-seasons-v1`) | 1.0121 | 0.1111 | 0.0498 | 4.786 | 3.410 | 1.456 | 0.0907 |
| xG Poisson (recent form) (`xg-poisson-recent-form-v1`) | 1.0169 | 0.1100 | 0.0509 | 4.843 | 3.462 | 1.463 | 0.0913 |
| xG Poisson (schedule load) (`xg-poisson-schedule-load-v1`) | 1.0119 | 0.1096 | 0.0505 | 4.774 | 3.401 | 1.450 | 0.0902 |
| xG Poisson (npxG strength, schedule load) (`xg-poisson-npxg-strength-v1`) | 1.0097 | 0.1076 | 0.0487 | 4.715 | 3.370 | 1.431 | 0.0892 |

### Final-test results

| Model | Match log loss | Playoff Brier | Shield Brier | Points MAE | Points CRPS | Position MAE | Position RPS |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| Straight-line pace (`straight-line-pace-v1`) | 1.0668 | 0.1214 | 0.0453 | 4.116 | 2.956 | 1.579 | 0.1060 |
| Current pace (`current-pace-v1`) | 1.0624 | 0.1211 | 0.0445 | 4.105 | 2.954 | 1.578 | 0.1059 |
| Results Poisson (`results-poisson-home-two-seasons-v1`) | 1.0582 | 0.1239 | 0.0456 | 4.287 | 3.077 | 1.608 | 0.1088 |
| xG Poisson (`xg-poisson-home-two-seasons-v1`) | 1.0478 | 0.1178 | 0.0421 | 3.998 | 2.842 | 1.530 | 0.1010 |
| xG Poisson (recent form) (`xg-poisson-recent-form-v1`) | 1.0499 | 0.1192 | 0.0417 | 4.027 | 2.864 | 1.546 | 0.1014 |
| xG Poisson (schedule load) (`xg-poisson-schedule-load-v1`) | 1.0467 | 0.1176 | 0.0419 | 3.995 | 2.839 | 1.528 | 0.1009 |
| xG Poisson (npxG strength, schedule load) (`xg-poisson-npxg-strength-v1`) | 1.0459 | 0.1168 | 0.0422 | 3.985 | 2.834 | 1.539 | 0.1015 |

### Pooled results (descriptive only)

| Model | Match log loss | Playoff Brier | Shield Brier | Points MAE | Points CRPS | Position MAE | Position RPS |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| Straight-line pace (`straight-line-pace-v1`) | 1.0549 | 0.1242 | 0.0508 | 4.540 | 3.260 | 1.583 | 0.1047 |
| Current pace (`current-pace-v1`) | 1.0505 | 0.1230 | 0.0509 | 4.539 | 3.267 | 1.579 | 0.1044 |
| Results Poisson (`results-poisson-home-two-seasons-v1`) | 1.0421 | 0.1236 | 0.0517 | 4.504 | 3.233 | 1.544 | 0.1020 |
| xG Poisson (`xg-poisson-home-two-seasons-v1`) | 1.0314 | 0.1147 | 0.0457 | 4.366 | 3.108 | 1.495 | 0.0962 |
| xG Poisson (recent form) (`xg-poisson-recent-form-v1`) | 1.0348 | 0.1149 | 0.0460 | 4.408 | 3.144 | 1.507 | 0.0967 |
| xG Poisson (schedule load) (`xg-poisson-schedule-load-v1`) | 1.0307 | 0.1138 | 0.0459 | 4.359 | 3.101 | 1.491 | 0.0959 |
| xG Poisson (npxG strength, schedule load) (`xg-poisson-npxg-strength-v1`) | 1.0293 | 0.1125 | 0.0452 | 4.326 | 3.084 | 1.489 | 0.0957 |

## Paired final-test comparisons

Differences are candidate minus incumbent; negative values favor the candidate.

| Candidate | Metric | Difference | 95% interval | Date blocks |
| --- | --- | ---: | ---: | ---: |
| `straight-line-pace-v1` | match_log_loss | +0.0151 | [-0.0052, +0.0352] | 296 |
| `straight-line-pace-v1` | playoff_brier | +0.0035 | [+0.0009, +0.0061] | 296 |
| `straight-line-pace-v1` | shield_brier | +0.0039 | [+0.0021, +0.0058] | 296 |
| `straight-line-pace-v1` | points_crps | +0.1058 | [+0.0672, +0.1452] | 296 |
| `straight-line-pace-v1` | position_rps | +0.0055 | [+0.0041, +0.0070] | 296 |
| `current-pace-v1` | match_log_loss | +0.0151 | [-0.0016, +0.0314] | 296 |
| `current-pace-v1` | playoff_brier | +0.0031 | [+0.0005, +0.0058] | 296 |
| `current-pace-v1` | shield_brier | +0.0030 | [+0.0010, +0.0051] | 296 |
| `current-pace-v1` | points_crps | +0.1031 | [+0.0655, +0.1416] | 296 |
| `current-pace-v1` | position_rps | +0.0054 | [+0.0040, +0.0068] | 296 |
| `results-poisson-home-two-seasons-v1` | match_log_loss | +0.0179 | [+0.0007, +0.0356] | 296 |
| `results-poisson-home-two-seasons-v1` | playoff_brier | +0.0064 | [+0.0035, +0.0093] | 296 |
| `results-poisson-home-two-seasons-v1` | shield_brier | +0.0037 | [+0.0021, +0.0054] | 296 |
| `results-poisson-home-two-seasons-v1` | points_crps | +0.2270 | [+0.1801, +0.2748] | 296 |
| `results-poisson-home-two-seasons-v1` | position_rps | +0.0083 | [+0.0068, +0.0098] | 296 |
| `xg-poisson-home-two-seasons-v1` | match_log_loss | +0.0019 | [+0.0004, +0.0035] | 296 |
| `xg-poisson-home-two-seasons-v1` | playoff_brier | +0.0003 | [+0.0001, +0.0005] | 296 |
| `xg-poisson-home-two-seasons-v1` | shield_brier | +0.0002 | [+0.0001, +0.0003] | 296 |
| `xg-poisson-home-two-seasons-v1` | points_crps | +0.0037 | [+0.0018, +0.0056] | 296 |
| `xg-poisson-home-two-seasons-v1` | position_rps | +0.0002 | [+0.0001, +0.0002] | 296 |
| `xg-poisson-recent-form-v1` | match_log_loss | +0.0033 | [-0.0019, +0.0086] | 296 |
| `xg-poisson-recent-form-v1` | playoff_brier | +0.0012 | [+0.0006, +0.0018] | 296 |
| `xg-poisson-recent-form-v1` | shield_brier | -0.0001 | [-0.0006, +0.0004] | 296 |
| `xg-poisson-recent-form-v1` | points_crps | +0.0257 | [+0.0128, +0.0388] | 296 |
| `xg-poisson-recent-form-v1` | position_rps | +0.0004 | [+0.0001, +0.0007] | 296 |
| `xg-poisson-npxg-strength-v1` | match_log_loss | -0.0018 | [-0.0060, +0.0024] | 296 |
| `xg-poisson-npxg-strength-v1` | playoff_brier | -0.0004 | [-0.0011, +0.0004] | 296 |
| `xg-poisson-npxg-strength-v1` | shield_brier | +0.0004 | [+0.0001, +0.0008] | 296 |
| `xg-poisson-npxg-strength-v1` | points_crps | -0.0020 | [-0.0154, +0.0126] | 296 |
| `xg-poisson-npxg-strength-v1` | position_rps | +0.0005 | [+0.0001, +0.0010] | 296 |

The JSON artifact is the machine-readable source for all development/final-test stage buckets and fixed-decile calibration tables.

## Selection

No candidate met the precommitted replacement rule, so `xg-poisson-schedule-load-v1` remains selected.

- `straight-line-pace-v1` did not qualify: evaluation-only reference model; excluded from selection.
- `current-pace-v1` did not qualify: final-test log-loss bootstrap interval was not entirely below zero; Shield Brier guardrail failed.
- `results-poisson-home-two-seasons-v1` did not qualify: final-test log-loss bootstrap interval was not entirely below zero; playoff Brier guardrail failed; Shield Brier guardrail failed.
- `xg-poisson-home-two-seasons-v1` did not qualify: final-test log-loss bootstrap interval was not entirely below zero.
- `xg-poisson-recent-form-v1` did not qualify: final-test log-loss bootstrap interval was not entirely below zero.
- `xg-poisson-npxg-strength-v1` did not qualify: final-test log-loss bootstrap interval was not entirely below zero.

## Limitations

- Historical ASA xG contains currently published or corrected values, not a reconstruction of when each value was first available.
- Historical kickoffs use the currently cached or corrected schedule, not an as-of reconstruction; a retrospective reschedule can reveal schedule knowledge that was unavailable at the cutoff.
- Daily UTC cutoffs prevent games on the same date from training one another.
