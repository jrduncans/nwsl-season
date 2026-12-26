# Model evaluation v2

Status: **complete**. Current default: `xg-poisson-schedule-load-carry-over-v1`. Recommended: **`xg-poisson-schedule-load-carry-over-v1`**.

Generated: 2026-12-26T19:43:25Z. Each season is played out 5,000 times from each day.

Git commit: `9e4f3d082d96ced2fb536af2dad7f0f182629eb1`.

To compare the models, each season is scored with the settings that did best in the others. [Evaluating the models](../publisher/README.md#evaluating-the-models) has the method and the rule.

## Scores

The mean over the seasons. Lower is better.

| Model | Points CRPS | Match log loss | Playoff Brier | Shield Brier | Position RPS | Points MAE | Position MAE |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| Straight-line pace (`straight-line-pace-v1`) | 3.3269 | 1.0530 | 0.1246 | 0.0509 | 0.1047 | 4.6344 | 1.5939 |
| Results Poisson (`results-poisson-home-two-seasons-v1`) | 3.3132 | 1.0394 | 0.1240 | 0.0517 | 0.1020 | 4.6197 | 1.5617 |
| xG Poisson (recent form) (`xg-poisson-recent-form-v1`) | 3.1272 | 1.0243 | 0.1183 | 0.0456 | 0.0965 | 4.4037 | 1.4841 |
| xG Poisson (schedule load) (`xg-poisson-schedule-load-v1`) | 3.1348 | 1.0258 | 0.1168 | 0.0471 | 0.0962 | 4.4181 | 1.4794 |
| xG Poisson (schedule load + last season) (`xg-poisson-schedule-load-carry-over-v1`) | 3.0478 | 1.0240 | 0.1104 | 0.0446 | 0.0929 | 4.3063 | 1.4360 |

## Compared with the default

Each model's score less the default's, so below zero is better, with its standard error over the seasons.

| Model | Score | Difference | Standard error | Better in |
| --- | --- | ---: | ---: | ---: |
| `straight-line-pace-v1` | Points CRPS | +0.2791 | 0.1439 | 3 of 10 |
| `straight-line-pace-v1` | Match log loss | +0.0290 | 0.0045 | 0 of 10 |
| `straight-line-pace-v1` | Playoff Brier | +0.0142 | 0.0094 | 3 of 10 |
| `straight-line-pace-v1` | Shield Brier | +0.0063 | 0.0067 | 4 of 10 |
| `straight-line-pace-v1` | Position RPS | +0.0118 | 0.0049 | 3 of 10 |
| `results-poisson-home-two-seasons-v1` | Points CRPS | +0.2654 | 0.0848 | 1 of 10 |
| `results-poisson-home-two-seasons-v1` | Match log loss | +0.0154 | 0.0063 | 2 of 10 |
| `results-poisson-home-two-seasons-v1` | Playoff Brier | +0.0136 | 0.0064 | 2 of 10 |
| `results-poisson-home-two-seasons-v1` | Shield Brier | +0.0071 | 0.0050 | 4 of 10 |
| `results-poisson-home-two-seasons-v1` | Position RPS | +0.0091 | 0.0028 | 2 of 10 |
| `xg-poisson-recent-form-v1` | Points CRPS | +0.0794 | 0.0474 | 3 of 10 |
| `xg-poisson-recent-form-v1` | Match log loss | +0.0003 | 0.0023 | 6 of 10 |
| `xg-poisson-recent-form-v1` | Playoff Brier | +0.0079 | 0.0022 | 1 of 10 |
| `xg-poisson-recent-form-v1` | Shield Brier | +0.0010 | 0.0025 | 6 of 10 |
| `xg-poisson-recent-form-v1` | Position RPS | +0.0036 | 0.0010 | 1 of 10 |
| `xg-poisson-schedule-load-v1` | Points CRPS | +0.0870 | 0.0439 | 2 of 10 |
| `xg-poisson-schedule-load-v1` | Match log loss | +0.0018 | 0.0023 | 4 of 10 |
| `xg-poisson-schedule-load-v1` | Playoff Brier | +0.0064 | 0.0021 | 2 of 10 |
| `xg-poisson-schedule-load-v1` | Shield Brier | +0.0025 | 0.0028 | 3 of 10 |
| `xg-poisson-schedule-load-v1` | Position RPS | +0.0032 | 0.0009 | 2 of 10 |

- `straight-line-pace-v1` doesn't pass: it is only here to compare with; Points CRPS is no better; Match log loss is worse by more than its standard error; Playoff Brier is worse by more than its standard error; Position RPS is worse by more than its standard error.
- `results-poisson-home-two-seasons-v1` doesn't pass: Points CRPS is no better; Match log loss is worse by more than its standard error; Playoff Brier is worse by more than its standard error; Shield Brier is worse by more than its standard error; Position RPS is worse by more than its standard error.
- `xg-poisson-recent-form-v1` doesn't pass: Points CRPS is no better; Playoff Brier is worse by more than its standard error; Position RPS is worse by more than its standard error.
- `xg-poisson-schedule-load-v1` doesn't pass: Points CRPS is no better; Playoff Brier is worse by more than its standard error; Position RPS is worse by more than its standard error.

## With the site's settings

The same scores for the models as the site has them, which is what the Model evaluation page shows. Some of these seasons helped to choose those settings, so the rule doesn't use these.

| Model | Points CRPS | Match log loss | Playoff Brier | Shield Brier | Position RPS | Points MAE | Position MAE |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| Straight-line pace (`straight-line-pace-v1`) | 3.3269 | 1.0530 | 0.1246 | 0.0509 | 0.1047 | 4.6344 | 1.5939 |
| Results Poisson (`results-poisson-home-two-seasons-v1`) | 3.2749 | 1.0379 | 0.1250 | 0.0513 | 0.1022 | 4.5681 | 1.5599 |
| xG Poisson (recent form) (`xg-poisson-recent-form-v1`) | 3.2062 | 1.0309 | 0.1169 | 0.0460 | 0.0965 | 4.5097 | 1.5096 |
| xG Poisson (schedule load) (`xg-poisson-schedule-load-v1`) | 3.1527 | 1.0266 | 0.1161 | 0.0462 | 0.0956 | 4.4468 | 1.4908 |
| xG Poisson (schedule load + last season) (`xg-poisson-schedule-load-carry-over-v1`) | 3.0356 | 1.0225 | 0.1117 | 0.0438 | 0.0930 | 4.2863 | 1.4383 |

## Points CRPS by season

| Model | 2016 | 2017 | 2018 | 2019 | 2021 | 2022 | 2023 | 2024 | 2025 | 2026 |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| `straight-line-pace-v1` | 2.758 | 3.384 | 3.772 | 3.285 | 3.274 | 3.718 | 2.061 | 3.925 | 3.004 | 4.091 |
| `results-poisson-home-two-seasons-v1` | 2.678 | 3.374 | 4.076 | 2.815 | 3.379 | 3.305 | 2.386 | 4.089 | 3.051 | 3.980 |
| `xg-poisson-recent-form-v1` | 2.947 | 3.374 | 3.562 | 2.506 | 3.168 | 3.094 | 2.203 | 4.084 | 2.708 | 3.627 |
| `xg-poisson-schedule-load-v1` | 2.908 | 3.268 | 3.684 | 2.544 | 3.165 | 3.089 | 2.258 | 4.115 | 2.684 | 3.634 |
| `xg-poisson-schedule-load-carry-over-v1` | 2.895 | 3.198 | 3.613 | 2.180 | 3.245 | 2.868 | 2.378 | 4.010 | 2.572 | 3.520 |

## Settings

What the site has, what did best over every season, and what each season was scored with.

| Model | Site | Best | Scored with |
| --- | --- | --- | --- |
| `results-poisson-home-two-seasons-v1` | start 8 | start 8 | start 8 (2016, 2021, 2022, 2023, 2025); start 12 (2017, 2018, 2019, 2024, 2026) |
| `xg-poisson-recent-form-v1` | start 8, half-life 60 days | start 4, half-life 240 days | start 4, half-life 240 days (2016, 2017, 2018, 2021, 2022, 2023, 2024, 2025, 2026); start 4, half-life 120 days (2019) |
| `xg-poisson-schedule-load-v1` | start 8, load ×1 | start 4, load ×3 | start 4, load ×3 (2016, 2017, 2021, 2022, 2023, 2024, 2025, 2026); start 6, load ×3 (2018, 2019) |
| `xg-poisson-schedule-load-carry-over-v1` | start 6, load ×1 | start 6, load ×3 | start 6, load ×3 (2016, 2017, 2019, 2021, 2022, 2024, 2025, 2026); start 8, load ×3 (2018); start 4, load ×3 (2023) |

## Seasons

| Season | Included | Completed | xG coverage | Note |
| --- | --- | ---: | ---: | --- |
| 2016 | yes | 100 | 100.0% | — |
| 2017 | yes | 120 | 100.0% | — |
| 2018 | yes | 108 | 100.0% | — |
| 2019 | yes | 108 | 100.0% | — |
| 2021 | yes | 118 | 100.0% | — |
| 2022 | yes | 132 | 100.0% | — |
| 2023 | yes | 132 | 100.0% | — |
| 2024 | yes | 182 | 100.0% | — |
| 2025 | yes | 182 | 100.0% | — |
| 2026 | yes | 240 | 100.0% | — |

## Limitations

- Ideas for models came from looking at some of these seasons, which choosing settings season by season can't undo. The more ideas are tried, the likelier it is that one passes by luck.
- Settings for a season are chosen with later seasons too. A forecast itself uses only what was known before its day.
- ASA's xG and kickoffs are the ones it publishes now, not those it had on the day.
