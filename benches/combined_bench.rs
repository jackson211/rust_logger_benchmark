use criterion::{criterion_group, criterion_main, BenchmarkId, Criterion, Throughput};
use log::Level;
use log_benchmark::{
    benchmark::Totals,
    logger_setup::{
        ConfiguredLogger, DeliveryReport, LoggerConfig, Output, Profile, Variant, ASYNC_LOGGERS,
        BATCH_SIZE, SYNC_LOGGERS,
    },
};
use std::{
    fs::File,
    hint::black_box,
    io::BufWriter,
    path::PathBuf,
    time::{Duration, Instant},
};

#[derive(Clone, Copy)]
enum Workload {
    Plain,
    Structured,
    Fixed,
    Span,
}
struct Case {
    name: &'static str,
    config: LoggerConfig,
    level: Level,
    message: String,
    workload: Workload,
    enqueue: bool,
}
impl Case {
    fn plain(name: &'static str, config: LoggerConfig, message: &str) -> Self {
        Self {
            name,
            config,
            level: Level::Info,
            message: message.into(),
            workload: Workload::Plain,
            enqueue: false,
        }
    }
    fn emit(&self, logger: &mut ConfiguredLogger) {
        let message = black_box(self.message.as_str());
        match self.workload {
            Workload::Plain | Workload::Fixed => logger.emit(self.level, message),
            Workload::Structured => logger.emit_structured(message),
            Workload::Span => logger.emit_in_span(message),
        }
    }
}

fn measure(
    logger: &mut ConfiguredLogger,
    iterations: u64,
    case: &Case,
    totals: &mut Totals,
) -> Duration {
    let _dispatch = logger.enter();
    let mut remaining = iterations;
    let mut elapsed = Duration::ZERO;
    while remaining > 0 {
        let count = remaining.min(case.config.batch_size as u64) as usize;
        let before = logger.stats.get_total_messages();
        let before_bytes = logger.stats.get_total_bytes();
        let enabled = logger.accepts(case.level);
        let expected = before + if enabled { count } else { 0 };
        let start = Instant::now();
        for _ in 0..count {
            case.emit(logger);
        }
        let producer = start.elapsed();
        if enabled {
            logger.finish(expected);
        } else {
            logger.stats.wait_for_messages(expected);
        }
        let duration = if case.enqueue || !enabled {
            producer
        } else {
            start.elapsed()
        };
        let bytes = logger.stats.get_total_bytes() - before_bytes;
        if enabled {
            assert!(bytes > 0, "enabled event produced no output");
        } else {
            assert_eq!(bytes, 0, "filtered event produced output");
        }
        totals.add(
            count,
            DeliveryReport {
                attempted: count,
                delivered: expected - before,
                output_records: expected - before,
                bytes,
                ..DeliveryReport::default()
            },
            duration,
        );
        elapsed += duration;
        remaining -= count as u64;
    }
    elapsed
}

fn steady(
    c: &mut Criterion,
    category: &str,
    cases: Vec<(String, Case)>,
    csv: &mut BufWriter<File>,
) {
    let mut group = c.benchmark_group(category);
    group.throughput(Throughput::Elements(1));
    for (label, case) in cases {
        let mut logger = ConfiguredLogger::with_config(case.name, case.config, Output::Discard);
        if matches!(case.workload, Workload::Fixed) {
            logger.set_fixed_fields();
        }
        let mut totals = Totals::default();
        group.bench_function(BenchmarkId::new(case.name, &label), |b| {
            b.iter_custom(|n| measure(&mut logger, n, &case, &mut totals))
        });
        let final_report = logger.shutdown(totals.delivered);
        assert_eq!(final_report.bytes, totals.bytes);
        let metric = if case.enqueue {
            "enqueue"
        } else if !(case.level <= case.config.threshold) {
            "filtered"
        } else {
            "completed"
        };
        totals
            .write(
                csv,
                &format!("{category}/{}/{label}", case.name),
                case.config.profile.name(),
                "discard",
                metric,
                case.config.batch_size,
            )
            .unwrap();
    }
    group.finish();
}

fn benchmark_loggers(c: &mut Criterion) {
    let batch = std::env::var("LOGGER_BENCH_BATCH_SIZE")
        .map(|v| {
            v.parse::<usize>()
                .expect("LOGGER_BENCH_BATCH_SIZE must be an integer")
        })
        .unwrap_or(BATCH_SIZE);
    assert!((1..=65_536).contains(&batch));
    let config = LoggerConfig {
        batch_size: batch,
        ..LoggerConfig::default()
    };
    let names: Vec<_> = SYNC_LOGGERS.iter().chain(ASYNC_LOGGERS).copied().collect();
    let output_dir = PathBuf::from("target/benchmark-output");
    std::fs::create_dir_all(&output_dir).unwrap();
    let timing_run = std::env::args().any(|arg| arg == "--bench")
        && !std::env::args().any(|arg| arg == "--test");
    let csv_path = std::env::var_os("LOGGER_BENCH_REPORT")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            output_dir.join(if timing_run {
                "stats.csv"
            } else {
                "smoke-stats.csv"
            })
        });
    if let Some(parent) = csv_path.parent() {
        std::fs::create_dir_all(parent).unwrap();
    }
    let mut csv = BufWriter::new(File::create(csv_path).unwrap());
    Totals::header(&mut csv).unwrap();

    let mut sizes = Vec::new();
    let mut enqueue = Vec::new();
    for size in [10, 100, 1000] {
        let message = "X".repeat(size);
        for &name in &names {
            sizes.push((size.to_string(), Case::plain(name, config, &message)));
        }
        for &name in ASYNC_LOGGERS {
            let mut case = Case::plain(name, config, &message);
            case.enqueue = true;
            enqueue.push((size.to_string(), case));
        }
    }
    steady(c, "completed/message_size", sizes, &mut csv);
    steady(
        c,
        &format!("enqueue_batch_{batch}/message_size"),
        enqueue,
        &mut csv,
    );

    let mut levels = Vec::new();
    let mut filtered = Vec::new();
    for level in [
        Level::Trace,
        Level::Debug,
        Level::Info,
        Level::Warn,
        Level::Error,
    ] {
        for &name in &names {
            let mut case = Case::plain(
                name,
                LoggerConfig {
                    threshold: Level::Trace,
                    ..config
                },
                "Message for level comparison",
            );
            case.level = level;
            levels.push((level.to_string(), case));
            if level > Level::Info {
                let mut case = Case::plain(name, config, "Filtered message");
                case.level = level;
                filtered.push((level.to_string(), case));
            }
        }
    }
    steady(c, "completed/enabled_levels", levels, &mut csv);
    steady(c, "filtered/at_info_threshold", filtered, &mut csv);

    let mut fields = Vec::new();
    for name in [
        "slog",
        "tracing",
        "rasant",
        "slog_async",
        "tracing_async",
        "rasant_async",
    ] {
        let mut case = Case::plain(name, config, "Structured message");
        case.workload = Workload::Structured;
        fields.push(("per_call".into(), case));
    }
    for name in ["rasant", "rasant_async"] {
        let mut case = Case::plain(name, config, "Structured message");
        case.workload = Workload::Fixed;
        fields.push(("fixed".into(), case));
    }
    steady(c, "completed/structured_fields", fields, &mut csv);

    let mut variants = Vec::new();
    for &variant in Variant::ALL {
        for &name in &names {
            if variant.supported(name) {
                variants.push((
                    variant.name().into(),
                    Case::plain(name, LoggerConfig { variant, ..config }, "Feature message"),
                ));
            }
        }
    }
    steady(c, "features", variants, &mut csv);
    let spans = ["tracing", "tracing_async"]
        .into_iter()
        .map(|name| {
            let mut case = Case::plain(name, config, "Feature message");
            case.workload = Workload::Span;
            ("create_enter_emit_drop".into(), case)
        })
        .collect();
    steady(c, "spans", spans, &mut csv);

    // Matched lifecycle batches allow native lossy defaults to be accounted for
    // only after all workers have drained. Creation and file truncation are untimed.
    let mut group = c.benchmark_group("profiles_and_sinks/lifecycle_batch_attempted_calls");
    group.throughput(Throughput::Elements(batch as u64));
    for profile in [Profile::Normalized, Profile::Idiomatic] {
        for sink in ["discard", "memory", "file"] {
            for &name in &names {
                let lossy = profile == Profile::Idiomatic
                    && matches!(name, "slog_async" | "tracing_async" | "ftlog");
                let label = format!(
                    "{}/{sink}",
                    if lossy {
                        "idiomatic_lossy"
                    } else {
                        profile.name()
                    }
                );
                let path = output_dir.join(format!("scratch-{name}-{}-{sink}.log", profile.name()));
                let mut totals = Totals::default();
                group.bench_function(BenchmarkId::new(&label, name), |b| {
                    b.iter_custom(|n| {
                        let mut elapsed = Duration::ZERO;
                        for _ in 0..n {
                            let output = match sink {
                                "discard" => Output::Discard,
                                "memory" => Output::memory(),
                                _ => Output::file(&path).unwrap(),
                            };
                            let mut logger = ConfiguredLogger::with_config(
                                name,
                                LoggerConfig { profile, ..config },
                                output.clone(),
                            );
                            let dispatch = logger.enter();
                            let start = Instant::now();
                            for _ in 0..batch {
                                logger.emit(Level::Info, black_box("Profile comparison message"));
                            }
                            drop(dispatch);
                            let report = logger.shutdown(batch);
                            let duration = start.elapsed();
                            output.verify_size(report.bytes); // untimed file/capture validation
                            totals.add(batch, report, duration);
                            elapsed += duration;
                        }
                        elapsed
                    })
                });
                totals
                    .write(
                        &mut csv,
                        &format!(
                            "profiles_and_sinks/lifecycle_batch_attempted_calls/{label}/{name}"
                        ),
                        profile.name(),
                        sink,
                        "lifecycle",
                        batch,
                    )
                    .unwrap();
                if totals.calls > 0 {
                    eprintln!("Delivery {label}/{name}: attempted={} delivered={} dropped={} control_records={} formatted_bytes={}", totals.calls, totals.delivered, totals.dropped, totals.control_records, totals.bytes);
                }
            }
        }
    }
    group.finish();

    let mut clocks = c.benchmark_group("timestamp_source/acquisition_only");
    clocks.bench_function("std_system_time", |b| {
        b.iter(|| black_box(std::time::SystemTime::now()))
    });
    clocks.bench_function("chrono_utc", |b| b.iter(|| black_box(chrono::Utc::now())));
    clocks.bench_function("time_offset_datetime", |b| {
        b.iter(|| black_box(time::OffsetDateTime::now_utc()))
    });
    clocks.finish();
}

criterion_group!(benches, benchmark_loggers);
criterion_main!(benches);
