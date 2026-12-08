# Rust Logging Crates Benchmark

One Criterion executable compares seven logger families using ten sync/async
configurations. The demo, file tests and benchmarks all construct loggers through
`ConfiguredLogger::with_config` in `src/logger_setup/benchmark_setups.rs`.
There is no separate demo configuration. Requires Rust 1.88 or newer.

See the [benchmark results](BENCHMARK_RESULTS.md) for the saved measurements,
confidence intervals, delivery losses and comparison limits.

## Demo and output inspection

```sh
cargo run -- --logger all --profile normalized
cargo run -- --logger all --profile idiomatic --output memory
cargo run -- --logger all --output file --directory target/demo-logs --count 100
cargo run -- --logger tracing --variant metadata --span --output memory
cargo run -- --logger rasant_async --structured --output memory
cargo run -- --logger slog_async --profile idiomatic --output discard --count 200000
cargo run -- --help
```

The demo defaults to stdout; benchmarks never use the terminal. Select `discard`,
`memory` or `file` to use exactly the same destinations as the benchmarks.
Summaries on stderr report application delivery, loss, control records and actual
formatted byte totals. `--logger all` skips unsupported feature combinations;
an explicitly selected unsupported combination is an error.

## Profiles and configuration goals

**Normalized** compares similar information: UTC timestamps with millisecond
precision, no ANSI or target/thread metadata, and lossless async operation. Extra
sink buffering is disabled. Native formatters remain in use, so punctuation,
level names and some native fields differ. ftlog retains its queue-delay field;
Rasant can add source attributes at TRACE. This is not an identical-byte formatter
microbenchmark. Shared wrappers, output counters and delivery checks contribute
to measured costs.

**Idiomatic** preserves representative native formatter, buffering and async queue
policies, while controlling the level threshold, output destination, explicit
sync/async selection and newline framing. This is a native-defaults preset, not a
claim about untouched zero-configuration terminal behavior. In particular, slog
uses its native full formatter with a plain decorator for the non-terminal sink;
tracing keeps its native ANSI formatting; fern's native output is message-only.
Local timestamps and extra metadata are retained where native defaults use them.

| Configuration | Normalized async policy | Idiomatic async policy |
| --- | --- | --- |
| slog-async | blocking, queue size = batch size | native 128-record queue, drop and report |
| tracing-appender | non-lossy, queue size = batch size | native 128,000-line queue, lossy |
| ftlog | blocking, queue size = batch size | native 100,000-record queue, lossy |
| Rasant async | native growing queue, bounded workload window | native growing queue and buffered sink |

Low-volume workloads may not overflow native queues. Zero observed drops is a
workload result, not a guarantee of a lossless default. Regression tests block the
output worker and exceed each lossy queue's capacity to verify loss accounting.

## Coverage

| Logger | Sync | Async | Native structured workload |
| --- | --- | --- | --- |
| fern | yes | — | — |
| log4rs | yes | — | — |
| env_logger | yes | — | — |
| slog | yes | slog-async | per-call fields |
| tracing | yes | tracing-appender | per-call fields; span context |
| ftlog | — | yes | — |
| Rasant | yes | yes | per-call and fixed fields |

There are **259 cases**, in one Criterion report:

- `completed/message_size`: 10-, 100- and 1,000-byte inputs, all configurations (30).
- `enqueue_batch_N/message_size`: the same sizes on async configurations (12).
- `completed/enabled_levels`: five enabled levels at a TRACE threshold (50).
- `filtered/at_info_threshold`: rejected TRACE and DEBUG calls (20).
- `completed/structured_fields`: matching message and `foo="xyz", bar=123` on
  slog, tracing and Rasant, sync/async, plus Rasant fixed fields (8).
- `features`: baseline plus supported individual format/configuration changes (74).
- `spans`: tracing sync/async, including create, enter, event and drop (2).
- `profiles_and_sinks/lifecycle_batch_attempted_calls`: both profiles on discard,
  memory and file destinations, for every configuration (60).
- `timestamp_source/acquisition_only`: SystemTime, chrono UTC and time's
  OffsetDateTime acquisition, separately from formatting (3).

Feature variants change one dimension relative to the normalized baseline:

| Variant | Supported configurations |
| --- | --- |
| `metadata`: target/name and file/line | all ten; source location is the shared emitter |
| `seconds`, `nanoseconds` | all ten |
| `local_detected`: per-record local conversion | all except ftlog |
| `local_fixed`: offset captured at setup | fern, env_logger, slog and tracing sync/async, ftlog |
| `ansi`: native colored formatting | tracing and Rasant sync/async |
| `no_timestamp`: omit timestamp text | all except Rasant |
| `fixed_clock_control`: frozen timestamp, synthetic control | fern, env_logger, slog and tracing sync/async |

Unsupported means unsupported by this common-sink adapter, not necessarily by the
library in every environment. Slog terminal coloring is not routed to the memory
sink. ftlog's local timezone is fixed at setup; it has no per-record detected-local
case. Frozen timestamps isolate acquisition work where a custom clock is possible;
they do not represent a production cached-clock implementation. Acquisition-only
microbenchmarks do not swap every framework's internal clock implementation.

## Running and shortening the cycle

```sh
# Correctness tests, CLI/file tests and every Criterion case in smoke mode
cargo test --all-targets --all-features

# Full run: Criterion defaults, 100 samples, 3s warm-up, 5s measurement
cargo bench --bench combined_bench

# Short timing validation of the complete matrix (less precise)
cargo bench --bench combined_bench -- --sample-size 10 --warm-up-time 0.05 --measurement-time 0.1 --noplot

# Select a category and reduce the batch/queue size
LOGGER_BENCH_BATCH_SIZE=64 cargo bench --bench combined_bench -- features --sample-size 10 --warm-up-time 0.05 --measurement-time 0.1 --noplot
```

`LOGGER_BENCH_BATCH_SIZE` accepts 1..=65536 (default 1024). It controls the workload
window and normalized queue capacities. Idiomatic queues retain their native
capacities. Criterion controls repetition counts from sample size and measurement
length; batch size controls how many records precede each completion barrier.
The full matrix takes at least 35 minutes; use filters and short settings while
iterating. Keep unrelated workloads off the machine for performance rankings.

## Delivery, output bytes and files

`completed/*`, `features` and `spans` time producer calls **and sink delivery**.
Batches contain at most N records, and the final batch may be smaller. Async
backlogs do not carry application records between samples. Rasant's async `flush`
is nonblocking, so the sink's record counter establishes delivery. Filtered calls
must write zero bytes. Tracing-appender formats on the producer before handing
bytes to its worker; other async implementations split work differently.

`enqueue_batch_N/*` times producer calls only. Delivery and losslessness are still
checked after each batch, outside its timer. Backpressure can affect these
producer-call costs. They are not completed throughput or end-to-end latency.

Profile/sink cases use matched **lifecycle batches**: each iteration constructs a
fresh logger outside its timer, then times emitting N records and shutting down /
draining its workers. This safely captures native lossy defaults and buffered
output. Setup, file creation/truncation and file/capture size validation are
untimed. Worker teardown is timed, so compare these cases with one another rather
than directly with steady-state per-call results. Criterion reports attempted
calls/second here, including dropped attempts; lossy cases are explicitly labeled
`idiomatic_lossy`, with delivery summaries beside their results.

`target/benchmark-output/stats.csv` contains exact aggregate output accounting for
warm-up and measured invocations: calls, delivered application records, dropped
records, overflow-control records, formatted bytes, timed duration, bytes per
delivered application record, and formatted output bytes/second. Native overflow
notices contribute to output bytes but not delivered application-record counts.
Enqueue rows deliberately leave completed-byte throughput blank. Filtered rows
have calls but no delivered or dropped records. These aggregate rates are separate
from Criterion's sampled estimates and confidence intervals.

Override the CSV path with `LOGGER_BENCH_REPORT`. Smoke mode writes
`target/benchmark-output/smoke-stats.csv`. Criterion's graphs and estimates remain
under `target/criterion`; the three acquisition-only cases have no output rows.
Record the toolchain, OS, CPU, power settings and generated `Cargo.lock` alongside
results. Results from older harness/configuration versions are not comparable.

Memory cases retain actual formatted bytes. File cases overwrite bounded scratch
files under `target/benchmark-output` each batch, rather than accumulating logs
throughout a long run. Byte counters must match capture length / file size. File
measurements include writes to the OS and flushing userspace buffers; they do not
call fsync or establish durable storage throughput. I/O errors fail validation.

Record counting handles fragmented and batched writes. Workload messages have no
embedded newlines. Every lossless batch must deliver exactly its expected records
within 30 seconds; stress tests also check sequence order and duplication. Native
lossy workloads are accounted for only after shutdown, and slog overflow notices
are separated from application records. Configuration diagnostics at Rasant TRACE
teardown are silenced after workload completion.

The suite covers single-producer text logging, not multi-producer scalability,
JSON performance, network output or p95/p99 end-to-end latency. Such workloads
require separate measurement contracts rather than a universal logger ranking.
