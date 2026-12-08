# Rust logging benchmark results

Snapshot documented on **2026-12-08** from the existing local Criterion results. No benchmarks were rerun to prepare this report.

## Mac mini specifications (reference)

Current machine details inspected on **2026-12-08** using `system_profiler`, `sw_vers`, `uname`, `rustc --version` and `cargo --version`. These provide reference context; they were not captured alongside the saved benchmark run.

| Component | Specification |
| --- | --- |
| Model | Mac mini (`Mac16,10`) |
| Chip | Apple M4 |
| CPU | 10 cores (4 performance, 6 efficiency) |
| Unified memory | 24 GB |
| Architecture | Apple Silicon (`arm64`) |
| Operating system | macOS 27.0.1 (build `26A434`) |
| Rust compiler | `rustc 1.100.1 (20ddd0171 2026-11-25)` |
| Cargo | `cargo 1.100.1 (3acc79c0c 2026-11-05)` |

## Summary

- **Rasant has the lowest point estimate at all three input sizes in the normalized completed-workload comparison:** 75.7 ns/call for 10 bytes, 90.9 ns/call for 100 bytes, and 201.3 ns/call for 1,000 bytes. For the 100-byte case, fern measures 269.7 ns/call, about 2.97 times as long. These are results for this single-producer adapter and its discard sink, not a universal ranking of the libraries.
- **Producer cost and delivery cost give different comparisons.** With 100-byte inputs, `slog_async` measures 72.4 ns/call for enqueueing and 451.9 ns/call including completion. `rasant_async` measures 106.2 ns/call and 116.7 ns/call respectively. The two categories are independently sampled; subtracting them does not measure queue latency.
- **Loss changes the meaning of native-default results.** Idiomatic `slog_async` drops 79.10% of attempted records on discard, 79.57% on memory, and 85.83% on file. Its lifecycle timings describe attempted calls, not delivery of every record.
- All **259 current cases** have saved estimates with **100 samples each**. Another **44 saved cases** belong to older groups or superseded structured-field labels and are excluded. Some intervals are wide, so small differences and unexpected orderings need another controlled run before drawing conclusions.

## How to read these results

Every timing cell is **point estimate [95% confidence interval]**; lower is better. Criterion stores times in nanoseconds. This report uses the saved regression **slope** when available (244 cases) and the saved **mean** for flat-sampled cases without a slope (15 cases). Confidence intervals describe uncertainty in that estimate; they are not p95/p99 event latencies.

Steady-state tables use **ns/call** and the normalized profile with a discard sink. A workload window contains at most **1,024 records**. Completed timings include producer calls and sink delivery; enqueue timings stop before the completion check but can still include backpressure. Normalized formatting uses UTC millisecond timestamps, no ANSI or extra target/thread metadata, and lossless async policies. Native formatters still differ in punctuation, fields and byte counts. Shared adapter work and output counters are included.

Lifecycle tables instead use **µs per 1,024 attempted calls**, including worker shutdown/drain. Logger construction and destination creation are outside the timer. Compare lifecycle cases with each other rather than treating them as steady-state per-call costs. “Async” identifies the configuration; ftlog is async-only in this suite. See the [README configuration and measurement contracts](README.md#delivery-output-bytes-and-files) for more detail.

## Completed logging by message size

Group: `completed/message_size` (30 cases). INFO-level messages contain the indicated number of ASCII `X` bytes. Sizes describe input text, not total formatted output. **Unit: ns/call.**

| Configuration | 10-byte input | 100-byte input | 1,000-byte input |
| --- | --- | --- | --- |
| `fern` | 256.3 [255.4, 257.3] | 269.7 [267.8, 271.9] | 386.5 [385.1, 387.9] |
| `log4rs` | 276.8 [275.3, 278.2] | 280.3 [278.4, 282.6] | 397.9 [395.8, 400.4] |
| `env_logger` | 334.8 [333.3, 336.3] | 441.0 [436.8, 446.1] | 1,424.4 [1,417.3, 1,432.2] |
| `slog` | 318.3 [316.6, 320.2] | 423.4 [401.7, 450.2] | 527.8 [525.1, 530.8] |
| `tracing` | 281.8 [279.9, 283.9] | 801.7 [769.2, 842.2] | 2,518.5 [2,492.0, 2,551.1] |
| `rasant` | 75.7 [75.2, 76.2] | 90.9 [86.8, 96.9] | 201.3 [200.5, 202.1] |
| `slog_async` | 432.5 [399.6, 469.5] | 451.9 [446.5, 457.8] | 621.2 [613.2, 630.8] |
| `tracing_async` | 570.1 [528.5, 619.9] | 566.7 [562.4, 571.7] | 2,721.7 [2,698.2, 2,755.2] |
| `ftlog` | 450.1 [423.0, 482.7] | 359.4 [355.7, 363.8] | 700.6 [654.6, 742.7] |
| `rasant_async` | 115.5 [112.3, 119.2] | 116.7 [115.0, 118.6] | 261.7 [253.2, 270.5] |

At 100 bytes, the reciprocal of the point estimate is approximately **11.00 million completed records/s** for `rasant` and **3.71 million records/s** for fern (`1,000 / ns_per_call`, expressed in millions/s). This describes the measured discard workload, not durable file or network throughput.

## Async producer calls by message size

Group: `enqueue_batch_1024/message_size` (12 cases). Delivery and losslessness are checked after each batch outside the timer. **Unit: ns/call.**

| Configuration | 10-byte input | 100-byte input | 1,000-byte input |
| --- | --- | --- | --- |
| `slog_async` | 63.1 [60.8, 65.5] | 72.4 [69.8, 75.2] | 265.2 [239.0, 293.5] |
| `tracing_async` | 470.6 [455.9, 484.7] | 715.7 [693.6, 740.2] | 5,409.1 [4,270.9, 6,738.3] |
| `ftlog` | 120.6 [114.1, 127.0] | 138.4 [119.6, 157.5] | 411.9 [342.4, 493.9] |
| `rasant_async` | 107.8 [105.9, 109.7] | 106.2 [102.5, 111.5] | 117.4 [110.7, 125.1] |

For tracing-appender, formatting occurs on the producer before bytes are handed to the worker. Other async implementations divide work differently. In particular, the wide 1,000-byte `tracing_async` enqueue interval and its higher estimate than the separately measured completed case should not be interpreted as a negative delivery cost.

## Enabled levels and filtered calls

Group: `completed/enabled_levels` (50 cases). All five levels are enabled at a TRACE threshold and emit `Message for level comparison`. **Unit: ns/call.**

| Configuration | TRACE | DEBUG | INFO | WARN | ERROR |
| --- | --- | --- | --- | --- | --- |
| `fern` | 277.8 [271.0, 286.1] | 256.2 [255.4, 257.0] | 255.4 [254.3, 256.5] | 255.3 [254.4, 256.2] | 259.7 [257.6, 262.1] |
| `log4rs` | 271.2 [268.6, 274.4] | 265.5 [263.8, 268.1] | 263.1 [262.2, 264.1] | 265.0 [263.1, 267.2] | 269.2 [267.5, 271.0] |
| `env_logger` | 351.1 [346.7, 356.4] | 344.3 [342.5, 346.2] | 341.2 [339.5, 343.0] | 356.3 [352.7, 360.2] | 383.6 [364.6, 412.8] |
| `slog` | 327.4 [325.9, 329.1] | 327.2 [326.0, 328.6] | 322.7 [321.4, 324.1] | 337.1 [331.8, 342.9] | 335.1 [330.6, 340.4] |
| `tracing` | 325.8 [323.7, 328.0] | 326.8 [323.8, 330.2] | 325.2 [323.1, 327.5] | 340.4 [334.4, 348.1] | 326.4 [323.1, 330.6] |
| `rasant` | 198.1 [197.4, 199.1] | 75.3 [74.9, 75.8] | 75.1 [74.7, 75.5] | 77.7 [77.1, 78.5] | 75.2 [74.9, 75.7] |
| `slog_async` | 374.2 [373.0, 375.5] | 373.7 [372.0, 375.6] | 378.7 [376.2, 382.3] | 413.2 [397.4, 431.1] | 386.9 [379.3, 399.8] |
| `tracing_async` | 386.9 [382.3, 393.6] | 400.4 [392.3, 409.3] | 391.4 [385.9, 398.2] | 443.9 [425.1, 467.1] | 403.1 [392.7, 416.2] |
| `ftlog` | 305.3 [300.0, 312.3] | 319.3 [314.2, 325.2] | 303.7 [300.9, 307.4] | 320.2 [313.8, 328.5] | 319.0 [314.5, 324.5] |
| `rasant_async` | 165.6 [163.9, 168.1] | 116.2 [113.5, 119.5] | 103.7 [102.4, 105.4] | 114.2 [111.0, 117.9] | 113.5 [105.0, 124.6] |

Rasant adds source attributes at TRACE, so its TRACE result is not the same formatted workload as its INFO result.

Group: `filtered/at_info_threshold` (20 cases). TRACE and DEBUG are rejected at an INFO threshold; accounting records zero delivered messages and zero output bytes. **Unit: ns/call.**

| Configuration | TRACE | DEBUG |
| --- | --- | --- |
| `fern` | 4.33 [4.16, 4.54] | 3.91 [3.89, 3.95] |
| `log4rs` | 18.48 [17.79, 19.36] | 17.52 [17.04, 18.16] |
| `env_logger` | 4.76 [4.62, 4.95] | 4.35 [4.33, 4.38] |
| `slog` | 2.47 [2.46, 2.50] | 2.43 [2.42, 2.45] |
| `tracing` | 1.54 [1.53, 1.54] | 1.30 [1.28, 1.34] |
| `rasant` | 2.35 [2.32, 2.39] | 2.32 [2.32, 2.33] |
| `slog_async` | 2.27 [2.25, 2.29] | 2.26 [2.24, 2.28] |
| `tracing_async` | 1.55 [1.54, 1.57] | 1.30 [1.29, 1.31] |
| `ftlog` | 130.13 [125.28, 136.74] | 126.68 [124.75, 129.53] |
| `rasant_async` | 2.34 [2.33, 2.35] | 2.33 [2.32, 2.34] |

## Structured fields and spans

Group: `completed/structured_fields` (8 cases). The message is `Structured message` with `foo="xyz", bar=123`; Rasant also has fixed-field cases configured before timing. **Unit: ns/call.**

| Configuration | Per-call fields | Fixed fields |
| --- | --- | --- |
| `slog` | 402.5 [396.0, 409.6] | — |
| `tracing` | 393.3 [391.3, 395.3] | — |
| `rasant` | 181.3 [177.1, 185.1] | 137.6 [136.7, 138.7] |
| `slog_async` | 468.4 [464.9, 472.6] | — |
| `tracing_async` | 471.2 [462.7, 481.9] | — |
| `rasant_async` | 160.3 [157.0, 163.5] | 147.6 [146.3, 149.0] |

Group: `spans` (2 cases). Each call creates and enters a tracing span, emits `Feature message`, then drops the span. **Unit: ns/call.**

| Configuration | Create / enter / emit / drop |
| --- | --- |
| `tracing` | 588.6 [586.8, 590.7] |
| `tracing_async` | 632.7 [628.2, 638.4] |

## Formatting and configuration features

Group: `features` (74 cases). Each variant changes one dimension from that configuration’s normalized baseline and emits `Feature message`. **Unit: ns/call.** A dash means the adapter does not support that variant; it is not a zero-time result. Unsupported combinations are described in the [README feature matrix](README.md#coverage).

### Baseline, metadata and timestamp precision

| Configuration | Baseline | Metadata | Seconds | Nanoseconds |
| --- | --- | --- | --- | --- |
| `fern` | 256.6 [254.2, 259.8] | 299.5 [298.3, 300.9] | 364.5 [338.5, 392.9] | 263.7 [259.8, 269.0] |
| `log4rs` | 265.1 [263.8, 266.9] | 309.2 [307.9, 310.5] | 360.0 [334.1, 390.4] | 276.4 [271.0, 283.2] |
| `env_logger` | 330.7 [328.3, 333.3] | 428.6 [426.1, 431.1] | 315.5 [306.8, 326.9] | 353.9 [346.6, 362.9] |
| `slog` | 300.9 [299.4, 302.7] | 434.3 [432.3, 436.7] | 309.1 [307.7, 310.5] | 327.6 [321.1, 335.9] |
| `tracing` | 295.2 [293.4, 297.2] | 382.2 [379.6, 384.9] | 275.5 [273.1, 278.1] | 336.9 [313.0, 369.6] |
| `rasant` | 75.1 [74.8, 75.6] | 254.6 [251.5, 257.5] | 75.8 [74.7, 77.4] | 79.7 [76.0, 84.4] |
| `slog_async` | 347.9 [346.2, 349.7] | 487.1 [479.8, 496.4] | 368.1 [356.4, 383.2] | 384.3 [361.4, 417.1] |
| `tracing_async` | 354.8 [353.6, 356.2] | 442.6 [441.0, 444.5] | 345.8 [337.0, 359.7] | 408.5 [386.1, 435.8] |
| `ftlog` | 301.1 [299.4, 303.0] | 339.9 [335.3, 345.8] | 294.1 [286.6, 305.4] | 304.4 [292.1, 317.7] |
| `rasant_async` | 98.5 [97.7, 99.4] | 218.3 [211.0, 225.0] | 102.0 [99.9, 104.6] | 102.8 [100.5, 105.5] |

### Local time, ANSI and timestamp controls

| Configuration | Detected local | Fixed local | ANSI | No timestamp | Frozen clock |
| --- | --- | --- | --- | --- | --- |
| `fern` | 391.6 [389.8, 393.9] | 604.5 [586.2, 624.4] | — | 52.8 [52.2, 53.5] | 223.1 [222.3, 224.0] |
| `log4rs` | 302.7 [301.3, 304.2] | — | — | 58.4 [58.0, 58.9] | — |
| `env_logger` | 474.3 [471.6, 477.1] | 967.0 [905.7, 1,044.5] | — | 107.5 [102.0, 114.9] | 300.9 [298.9, 303.1] |
| `slog` | 455.9 [453.2, 459.6] | 737.2 [690.1, 795.6] | — | 118.6 [116.3, 121.9] | 267.5 [265.7, 269.8] |
| `tracing` | 445.9 [434.4, 461.8] | 456.9 [431.5, 487.2] | 348.7 [345.9, 351.9] | 92.7 [90.0, 95.6] | 263.8 [261.0, 266.9] |
| `rasant` | 169.2 [159.3, 183.2] | — | 91.1 [90.8, 91.5] | — | — |
| `slog_async` | 531.6 [516.3, 550.3] | 768.0 [654.3, 898.6] | — | 160.1 [157.9, 163.0] | 313.9 [309.9, 319.0] |
| `tracing_async` | 499.6 [495.5, 504.7] | 1,072.1 [995.7, 1,153.5] | 405.3 [403.7, 407.1] | 145.7 [143.8, 148.0] | 320.4 [318.7, 322.3] |
| `ftlog` | — | 1,191.2 [1,077.8, 1,315.9] | — | 185.8 [184.2, 188.0] | — |
| `rasant_async` | 270.9 [236.7, 310.9] | — | 108.6 [107.2, 110.5] | — | — |

Removing timestamp text reduces the fern point estimate from **256.6 to 52.8 ns/call**, and tracing from **295.2 to 92.7 ns/call**. The frozen-clock cases are synthetic controls, not production timestamp-cache implementations. Local-time variants retain timezone text and native formatter behavior, so they do not isolate offset acquisition alone. The saved results include cases where seconds precision or a fixed local offset costs more than its baseline; no general speedup from those options is established here.

## Profiles and output destinations

Group: `profiles_and_sinks/lifecycle_batch_attempted_calls` (60 cases). Each iteration emits **1,024 attempted INFO calls** with `Profile comparison message` and shuts down/drains the logger. **Unit: µs/batch**, converted from Criterion nanoseconds by dividing by 1,000. To derive attempted calls/s, use `1,024 × 1,000,000 / µs_per_batch`. These values are not delivered-record throughput when drops occur.

### Normalized profile

All normalized lifecycle accounting rows report zero drops.

| Configuration | Discard | Memory | File |
| --- | --- | --- | --- |
| `fern` | 264.82 [262.33, 267.65] | 329.31 [323.63, 335.34] | 17,949.61 [16,645.50, 19,322.97] |
| `log4rs` | 478.54 [457.95, 498.99] | 353.18 [341.36, 367.61] | 16,008.03 [14,803.89, 17,332.00] |
| `env_logger` | 617.53 [599.78, 635.08] | 502.17 [455.40, 546.94] | 2,740.60 [2,550.46, 2,960.27] |
| `slog` | 568.67 [537.47, 601.99] | 658.96 [641.18, 675.64] | 2,172.28 [2,136.46, 2,211.02] |
| `tracing` | 468.70 [445.09, 493.25] | 634.23 [606.85, 661.45] | 2,751.96 [2,653.18, 2,855.57] |
| `rasant` | 83.71 [82.56, 85.01] | 198.65 [190.29, 207.61] | 10,758.67 [10,346.15, 11,220.06] |
| `slog_async` | 583.68 [558.28, 613.27] | 1,617.10 [1,518.98, 1,722.21] | 2,820.88 [2,694.12, 2,957.98] |
| `tracing_async` | 432.96 [424.79, 441.47] | 1,132.44 [1,030.78, 1,232.67] | 2,314.44 [2,216.55, 2,419.06] |
| `ftlog` | 358.99 [354.56, 364.58] | 654.40 [585.65, 735.11] | 4,986.41 [4,739.07, 5,231.27] |
| `rasant_async` | 125.53 [120.21, 131.44] | 384.61 [346.32, 431.71] | 9,367.65 [9,218.23, 9,543.26] |

### Idiomatic profile

Native formatter, sink buffering and queue policies differ. An asterisk marks the `idiomatic_lossy` policy used by `slog_async`, `tracing_async` and ftlog; measured losses are listed below. Fern’s native formatter is message-only, so its fast discard result carries less formatting work than the normalized profile.

| Configuration | Discard | Memory | File |
| --- | --- | --- | --- |
| `fern` | 28.76 [28.51, 29.11] | 42.22 [41.95, 42.51] | 3,233.28 [3,095.92, 3,431.03] |
| `log4rs` | 281.84 [278.58, 285.41] | 358.15 [345.00, 374.87] | 12,483.06 [12,314.64, 12,704.10] |
| `env_logger` | 275.00 [270.55, 280.22] | 308.04 [301.01, 316.42] | 2,104.99 [2,013.08, 2,209.68] |
| `slog` | 247.14 [244.88, 249.75] | 269.76 [266.72, 272.89] | 1,893.67 [1,847.74, 1,967.04] |
| `tracing` | 342.71 [340.13, 345.74] | 367.01 [360.76, 374.59] | 2,171.02 [2,088.21, 2,268.05] |
| `rasant` | 160.25 [158.11, 162.86] | 179.02 [170.09, 189.65] | 216.98 [211.60, 222.97] |
| `slog_async` * | 185.74 [179.49, 193.78] | 178.71 [176.28, 182.13] | 414.45 [375.59, 475.87] |
| `tracing_async` * | 444.45 [425.99, 470.14] | 421.58 [415.02, 430.82] | 1,896.31 [1,789.32, 2,024.17] |
| `ftlog` * | 677.98 [646.74, 714.34] | 607.29 [599.10, 615.96] | 2,257.41 [2,234.33, 2,284.42] |
| `rasant_async` | 186.96 [179.27, 196.79] | 183.48 [179.90, 187.66] | 240.95 [232.79, 251.67] |

File measurements include writes to the OS and userspace-buffer flushing, **without fsync**. They do not measure durable storage throughput. The file rankings differ from discard: for example, normalized `rasant` is **10,758.67 µs/batch** on file, while normalized slog is **2,172.28 µs/batch**. This is why the discard comparison should not be used as a universal logger ranking.

### Observed delivery losses

The following totals come from `stats.csv` and include warm-up and measured invocations; they are aggregate accounting, not Criterion confidence-interval estimates. Only the three idiomatic `slog_async` rows report dropped records. Overflow notices are counted separately from delivered application records.

| Idiomatic slog_async sink | Attempted | Delivered | Dropped | Drop rate | Overflow notices |
| --- | --- | --- | --- | --- | --- |
| discard | 47,803,392 | 9,992,747 | 37,810,645 | 79.10% | 3,982,440 |
| memory | 42,632,192 | 8,709,127 | 33,923,065 | 79.57% | 3,649,601 |
| file | 23,901,184 | 3,387,970 | 20,513,214 | 85.83% | 370,041 |

Idiomatic tracing-appender and ftlog record zero drops for these 1,024-call lifecycle batches. That observation does not guarantee lossless behavior under larger or sustained workloads. All non-filtered accounting rows reconcile as `attempted = delivered + dropped`; filtered rows have zero delivered/dropped records and zero bytes.

## Timestamp acquisition only

Group: `timestamp_source/acquisition_only` (3 cases). These measure clock acquisition without logger formatting or sink delivery. **Unit: ns/acquisition.**

| Clock | Estimate [95% CI] |
| --- | --- |
| `std_system_time` | 15.81 [15.74, 15.90] |
| `chrono_utc` | 34.47 [33.50, 35.67] |
| `time_offset_datetime` | 29.88 [29.34, 30.50] |

## Sources, coverage and reproduction

- **Evidence window:** selected `new/benchmark.json` file modification times span **2026-12-08 17:06:36–17:51:21 Asia/Shanghai (UTC+08:00)**. These are saved-file times, not an independently recorded start/end log.
- **Source selection:** the 256 unique case IDs in [`target/benchmark-output/stats.csv`](target/benchmark-output/stats.csv), plus the three acquisition-only cases, identify the 259 current results. For each ID, the corresponding `new/benchmark.json`, `new/estimates.json` and `new/sample.json` under [`target/criterion/`](target/criterion/) supply identity, timing estimates and sampling mode. `base/`, named baselines and `change/` are not used for cross-run claims.
- **Excluded results:** 36 cases from older `Log Message Size Comparison (Bench Configs)`, `Log Level Comparison (Info Level - Bench Configs)`, `Rasant Modes Comparison (INFO)` and `Slog Config Comparison (INFO)` groups, plus eight superseded structured-field labels. Selecting every `new/` directory would mix incompatible cases.
- **Harness:** [`benches/combined_bench.rs`](benches/combined_bench.rs), [`LoggerConfig`](src/logger_setup/config.rs), [`logger setups`](src/logger_setup/benchmark_setups.rs) and [`aggregate accounting`](src/benchmark.rs) define the workload contracts and output checks. The batch size in every selected accounting row is 1,024. All 259 sample files contain 100 samples: 244 linear and 15 flat.
- **Run metadata limit:** `gap-environment.json` records an earlier 10-sample validation run, while the selected results have 100 samples and its lockfile hash differs from the current lockfile. Its command parameters and environment are therefore not attributed to this later snapshot. The Mac mini specifications above describe the current machine for reference. Exact warm-up/measurement settings, CPU, OS, toolchain, power state and an immutable source/dependency revision were not captured with this run. Capture them with a fresh controlled run before making portable or regression claims.
- **Current local dependency reference:** `Cargo.lock` SHA-256 is `492c68436693090f359d9d2231dbd0cb803421ebdb439d20a363765ff53168c6` at documentation time. This identifies the inspected lockfile, not a proven run-time lockfile. Current resolved versions are Criterion 0.8.2; fern 0.7.1; log4rs 1.4.0; env_logger 0.11.12; slog 2.8.2 / slog-async 2.8.0; tracing 0.1.44 / tracing-subscriber 0.3.23 / tracing-appender 0.2.5; ftlog 0.2.18; Rasant 1.4.0.
- **Portability:** `target/` and `Cargo.lock` are ignored by Git. The raw-result links above work in the existing local workspace; the tables preserve the results when this Markdown is shared without build output.

To produce a new full run using the harness defaults (100 samples, 3 s warm-up, 5 s measurement):

```sh
LOGGER_BENCH_BATCH_SIZE=1024 cargo bench --bench combined_bench
```

Archive the new `target/criterion` results, `stats.csv`, exact command, source revision and working-tree patch, generated lockfile, toolchain, OS, CPU and power settings together. Use an empty Criterion output directory or the current case manifest when summarizing a later run, since old cases persist. The suite measures single-producer text logging; multi-producer scalability, JSON, network logging, durable I/O and tail latencies require separate workloads.
