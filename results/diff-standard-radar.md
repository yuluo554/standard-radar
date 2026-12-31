# Differential report: standard-radar

- cases: **60** · pass: **60** · fail: **0** · error: **0**

| case | python rc | rust rc | py stdout B | rs stdout B | result |
|---|---|---|---|---|---|
| help-main | 0 | 0 | 737 | 737 | PASS |
| help-noargs | 2 | 2 | 737 | 737 | PASS |
| help-fetch | 0 | 0 | 566 | 566 | PASS |
| help-snapshot | 0 | 0 | 331 | 331 | PASS |
| help-diff | 0 | 0 | 388 | 388 | PASS |
| help-parse | 0 | 0 | 285 | 285 | PASS |
| help-report | 0 | 0 | 516 | 516 | PASS |
| help-run | 0 | 0 | 774 | 774 | PASS |
| help-selftest | 0 | 0 | 224 | 224 | PASS |
| usage-parse-missing-arg | 2 | 2 | 0 | 0 | PASS |
| usage-report-bad-format | 2 | 2 | 0 | 0 | PASS |
| usage-fetch-bad-source | 2 | 2 | 0 | 0 | PASS |
| usage-fetch-bad-int | 2 | 2 | 0 | 0 | PASS |
| usage-diff-missing-value | 2 | 2 | 0 | 0 | PASS |
| usage-selftest-bogus | 2 | 2 | 0 | 0 | PASS |
| parse-mixed | 0 | 0 | 681 | 681 | PASS |
| parse-family-dash-variants | 0 | 0 | 397 | 397 | PASS |
| parse-pending-only | 0 | 0 | 187 | 187 | PASS |
| snapshot-real-capture | 0 | 0 | 88 | 88 | PASS |
| snapshot-duplicate-round | 1 | 1 | 0 | 0 | PASS |
| snapshot-missing-round | 1 | 1 | 0 | 0 | PASS |
| snapshot-no-raw | 1 | 1 | 0 | 0 | PASS |
| diff-full-replay | 0 | 0 | 720 | 720 | PASS |
| diff-full-replay-again | 0 | 0 | 720 | 720 | PASS |
| diff-span-r1-r3 | 0 | 0 | 694 | 694 | PASS |
| diff-span-r1-r2 | 0 | 0 | 724 | 724 | PASS |
| diff-from-without-to | 2 | 2 | 0 | 0 | PASS |
| diff-missing-round | 1 | 1 | 0 | 0 | PASS |
| diff-single-round-baseline | 0 | 0 | 82 | 82 | PASS |
| diff-empty-store | 1 | 1 | 0 | 0 | PASS |
| diff-bad-snapshot-json | 1 | 1 | 0 | 0 | PASS |
| diff-bad-schema | 1 | 1 | 0 | 0 | PASS |
| diff-bad-entry | 1 | 1 | 0 | 0 | PASS |
| diff-real-capture-store | 0 | 0 | 85 | 85 | PASS |
| report-both | 0 | 0 | 205 | 205 | PASS |
| report-md-subscription | 0 | 0 | 213 | 213 | PASS |
| report-html | 0 | 0 | 157 | 157 | PASS |
| report-sub-bad-json | 1 | 1 | 0 | 0 | PASS |
| report-sub-bad-version | 1 | 1 | 0 | 0 | PASS |
| report-sub-bad-groups | 1 | 1 | 0 | 0 | PASS |
| report-sub-missing-file | 0 | 0 | 156 | 156 | PASS |
| report-empty-store | 1 | 1 | 0 | 0 | PASS |
| report-real-capture-store | 0 | 0 | 210 | 210 | PASS |
| benchmark-text | 0 | 0 | 731 | 731 | PASS |
| benchmark-json | 0 | 0 | 1117 | 1117 | PASS |
| benchmark-check | 0 | 0 | 782 | 782 | PASS |
| benchmark-json-check | 0 | 0 | 1168 | 1168 | PASS |
| verify-ledger | 0 | 0 | 55 | 55 | PASS |
| gen-pairs-check | 0 | 0 | 42 | 42 | PASS |
| snapshot-generated-raw | 0 | 0 | 84 | 84 | PASS |
| report-generated-raw | 0 | 0 | 212 | 212 | PASS |
| diff-corpus-4-rounds | 0 | 0 | 13035 | 13035 | PASS |
| diff-corpus-span | 0 | 0 | 12828 | 12828 | PASS |
| report-corpus-both | 0 | 0 | 219 | 219 | PASS |
| report-corpus-example-subscriptions | 0 | 0 | 225 | 225 | PASS |
| diff-edges | 0 | 0 | 555 | 555 | PASS |
| report-edges-both | 0 | 0 | 210 | 210 | PASS |
| diff-scale-1k | 0 | 0 | 15864 | 15864 | PASS |
| diff-scale-10k | 0 | 0 | 157912 | 157912 | PASS |
| report-scale-10k | 0 | 0 | 223 | 223 | PASS |
