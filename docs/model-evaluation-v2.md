# Model evaluation v2

Status: **complete**. Current default: `xg-poisson-schedule-load-v1`. Recommended: **`xg-poisson-carry-over-v1`**.

Generated: 2026-12-25T07:17:08Z. Each season is played out 5,000 times from each day.

Git commit: `3500fe11b82b2d07f9094d136db5e3d34f6ce5e1`.

Each season is scored with the settings that did best in the others. [Evaluating the models](../publisher/README.md#evaluating-the-models) has the method and the rule.

## Scores

The mean over the seasons. Lower is better.

| Model | Points CRPS | Match log loss | Playoff Brier | Shield Brier | Position RPS | Points MAE | Position MAE |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| Straight-line pace (`straight-line-pace-v1`) | 3.3341 | 1.0530 | 0.1257 | 0.0518 | 0.1051 | 4.6425 | 1.5975 |
| Results Poisson (`results-poisson-home-two-seasons-v1`) | 3.3233 | 1.0396 | 0.1249 | 0.0525 | 0.1021 | 4.6334 | 1.5636 |
| xG Poisson (recent form) (`xg-poisson-recent-form-v1`) | 3.1304 | 1.0245 | 0.1190 | 0.0460 | 0.0966 | 4.4086 | 1.4852 |
| xG Poisson (schedule load) (`xg-poisson-schedule-load-v1`) | 3.1343 | 1.0259 | 0.1175 | 0.0474 | 0.0961 | 4.4179 | 1.4792 |
| xG Poisson (last season carried over) (`xg-poisson-carry-over-v1`) | 3.0382 | 1.0229 | 0.1109 | 0.0451 | 0.0929 | 4.2729 | 1.4302 |

## Compared with the default

Each model's score less the default's, so below zero is better, with its standard error over the seasons.

| Model | Score | Difference | Standard error | Better in |
| --- | --- | ---: | ---: | ---: |
| `straight-line-pace-v1` | Points CRPS | +0.1998 | 0.1035 | 3 of 10 |
| `straight-line-pace-v1` | Match log loss | +0.0271 | 0.0059 | 0 of 10 |
| `straight-line-pace-v1` | Playoff Brier | +0.0082 | 0.0076 | 3 of 10 |
| `straight-line-pace-v1` | Shield Brier | +0.0044 | 0.0051 | 5 of 10 |
| `straight-line-pace-v1` | Position RPS | +0.0089 | 0.0041 | 3 of 10 |
| `results-poisson-home-two-seasons-v1` | Points CRPS | +0.1890 | 0.0631 | 2 of 10 |
| `results-poisson-home-two-seasons-v1` | Match log loss | +0.0137 | 0.0068 | 2 of 10 |
| `results-poisson-home-two-seasons-v1` | Playoff Brier | +0.0074 | 0.0047 | 2 of 10 |
| `results-poisson-home-two-seasons-v1` | Shield Brier | +0.0051 | 0.0039 | 4 of 10 |
| `results-poisson-home-two-seasons-v1` | Position RPS | +0.0060 | 0.0026 | 3 of 10 |
| `xg-poisson-recent-form-v1` | Points CRPS | -0.0040 | 0.0172 | 5 of 10 |
| `xg-poisson-recent-form-v1` | Match log loss | -0.0013 | 0.0021 | 6 of 10 |
| `xg-poisson-recent-form-v1` | Playoff Brier | +0.0015 | 0.0011 | 3 of 10 |
| `xg-poisson-recent-form-v1` | Shield Brier | -0.0014 | 0.0007 | 7 of 10 |
| `xg-poisson-recent-form-v1` | Position RPS | +0.0004 | 0.0004 | 4 of 10 |
| `xg-poisson-carry-over-v1` | Points CRPS | -0.0961 | 0.0406 | 8 of 10 |
| `xg-poisson-carry-over-v1` | Match log loss | -0.0030 | 0.0030 | 7 of 10 |
| `xg-poisson-carry-over-v1` | Playoff Brier | -0.0066 | 0.0018 | 9 of 10 |
| `xg-poisson-carry-over-v1` | Shield Brier | -0.0023 | 0.0030 | 7 of 10 |
| `xg-poisson-carry-over-v1` | Position RPS | -0.0032 | 0.0013 | 8 of 10 |

- `straight-line-pace-v1` doesn't pass: it is only here to compare with; Points CRPS is no better; Match log loss is worse by more than its standard error; Playoff Brier is worse by more than its standard error; Position RPS is worse by more than its standard error.
- `results-poisson-home-two-seasons-v1` doesn't pass: Points CRPS is no better; Match log loss is worse by more than its standard error; Playoff Brier is worse by more than its standard error; Shield Brier is worse by more than its standard error; Position RPS is worse by more than its standard error.
- `xg-poisson-recent-form-v1` doesn't pass: Points CRPS is better by no more than its standard error; Playoff Brier is worse by more than its standard error.
- `xg-poisson-carry-over-v1` passes.

## Points CRPS by season

| Model | 2016 | 2017 | 2018 | 2019 | 2021 | 2022 | 2023 | 2024 | 2025 | 2026 |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| `straight-line-pace-v1` | 2.708 | 3.352 | 3.877 | 3.234 | 3.401 | 3.590 | 2.074 | 4.004 | 2.937 | 4.165 |
| `results-poisson-home-two-seasons-v1` | 2.655 | 3.334 | 4.189 | 2.776 | 3.512 | 3.182 | 2.376 | 4.177 | 2.983 | 4.049 |
| `xg-poisson-recent-form-v1` | 2.894 | 3.375 | 3.640 | 2.487 | 3.227 | 2.976 | 2.208 | 4.166 | 2.639 | 3.693 |
| `xg-poisson-schedule-load-v1` | 2.853 | 3.272 | 3.735 | 2.520 | 3.220 | 2.970 | 2.259 | 4.197 | 2.616 | 3.701 |
| `xg-poisson-carry-over-v1` | 2.797 | 3.197 | 3.665 | 2.220 | 3.292 | 2.876 | 2.295 | 3.882 | 2.606 | 3.553 |

## Settings

What the site has, what did best over every season, and what each season was scored with.

| Model | Site | Best | Scored with |
| --- | --- | --- | --- |
| `results-poisson-home-two-seasons-v1` | start 8 | start 8 | start 12 (2016, 2017, 2018, 2019, 2024, 2026); start 8 (2021, 2022, 2023, 2025) |
| `xg-poisson-recent-form-v1` | start 8, half-life 60 days | start 4, half-life 240 days | start 4, half-life 240 days (2016, 2017, 2021, 2022, 2023, 2024, 2025, 2026); start 4, half-life 120 days (2018, 2019) |
| `xg-poisson-schedule-load-v1` | start 8, load ×1 | start 4, load ×3 | start 4, load ×3 (2016, 2017, 2021, 2022, 2023, 2024, 2025, 2026); start 6, load ×3 (2018, 2019) |
| `xg-poisson-carry-over-v1` | start 6, load ×1 | start 6, load ×3 | start 6, load ×3 (2016, 2017, 2018, 2019, 2022, 2024, 2025, 2026); start 4, load ×3 (2021, 2023) |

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
