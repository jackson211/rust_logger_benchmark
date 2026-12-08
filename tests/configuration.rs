use log::Level;
use log_benchmark::logger_setup::{
    ConfiguredLogger, CountingWriter, LoggerConfig, Output, Profile, Variant, ASYNC_LOGGERS,
    SYNC_LOGGERS,
};
use std::{
    io::{self, Write},
    sync::{
        atomic::{AtomicBool, AtomicUsize, Ordering},
        Arc,
    },
    time::{Duration, Instant},
};

fn names() -> impl Iterator<Item = &'static str> {
    SYNC_LOGGERS.iter().chain(ASYNC_LOGGERS).copied()
}
static NEXT_FILE: AtomicUsize = AtomicUsize::new(0);
fn temporary_path() -> std::path::PathBuf {
    std::env::temp_dir().join(format!(
        "logger-comparison-{}-{}",
        std::process::id(),
        NEXT_FILE.fetch_add(1, Ordering::Relaxed)
    ))
}

fn capture(name: &str, config: LoggerConfig, count: usize) -> Vec<u8> {
    let output = Output::memory();
    let mut logger = ConfiguredLogger::with_config(name, config, output.clone());
    let dispatch = logger.enter();
    for _ in 0..count {
        logger.emit(Level::Info, "configuration probe");
    }
    drop(dispatch);
    let report = logger.shutdown(count);
    output.verify_size(report.bytes);
    assert_eq!(report.delivered + report.dropped, count);
    output.captured().unwrap()
}

#[test]
fn both_profiles_write_counted_files_and_captures_for_every_logger() {
    for profile in [Profile::Normalized, Profile::Idiomatic] {
        for name in names() {
            let config = LoggerConfig {
                profile,
                ..LoggerConfig::default()
            };
            assert!(!capture(name, config, 17).is_empty());
            let path = temporary_path();
            let output = Output::file(&path).unwrap();
            let mut logger = ConfiguredLogger::with_config(name, config, output.clone());
            let dispatch = logger.enter();
            for sequence in 0..17 {
                logger.emit(Level::Info, &format!("file probe {sequence}"));
            }
            drop(dispatch);
            let report = logger.shutdown(17);
            output.verify_size(report.bytes);
            let bytes = std::fs::read(&path).unwrap();
            assert_eq!(bytes.len(), report.bytes);
            let text = String::from_utf8(bytes).unwrap();
            assert_eq!(
                text.matches("file probe ").count(),
                report.delivered,
                "{profile:?}/{name}"
            );
            assert_eq!(text.lines().count(), report.output_records);
            assert!(text.contains("file probe 0"));
            drop(output);
            std::fs::remove_file(path).unwrap();
        }
    }
}

#[test]
fn teardown_at_trace_does_not_add_application_records() {
    for profile in [Profile::Normalized, Profile::Idiomatic] {
        for name in names() {
            let bytes = capture(
                name,
                LoggerConfig {
                    profile,
                    threshold: Level::Trace,
                    ..LoggerConfig::default()
                },
                1,
            );
            assert_eq!(
                String::from_utf8_lossy(&bytes)
                    .matches("configuration probe")
                    .count(),
                1
            );
        }
    }
}

#[test]
fn supported_feature_variants_are_real_output_changes() {
    for name in names() {
        for &variant in Variant::ALL {
            if !variant.supported(name) {
                continue;
            }
            let config = LoggerConfig {
                variant,
                ..LoggerConfig::default()
            };
            let bytes = capture(name, config, 1);
            let text = String::from_utf8(bytes).unwrap();
            assert_eq!(text.lines().count(), 1, "{name}/{variant:?}");
            assert!(text.contains("configuration probe"));
            match variant {
                Variant::Ansi => assert!(text.contains('\x1b'), "{name}"),
                Variant::Metadata => {
                    assert!(text.contains("benchmark_setups.rs"), "{name}: {text}");
                    // tracing's target is the shared emitter's module path.
                    assert!(
                        text.contains("comparison") || text.contains("logger_setup"),
                        "{name}: {text}"
                    );
                }
                Variant::NoTimestamp => {
                    assert!(!text.contains(&chrono::Utc::now().format("%Y-%m-%d").to_string()))
                }
                Variant::Seconds => {
                    assert_eq!(&text[10..11], " ");
                    assert_ne!(&text[19..20], ".", "{name}: {text}");
                }
                Variant::Nanoseconds => assert!(
                    text[20..29].bytes().all(|b| b.is_ascii_digit()),
                    "{name}: {text}"
                ),
                Variant::LocalDetected | Variant::LocalFixed => {
                    let timestamp =
                        chrono::NaiveDateTime::parse_from_str(&text[..23], "%Y-%m-%d %H:%M:%S%.3f")
                            .unwrap();
                    assert!(
                        (timestamp - chrono::Local::now().naive_local())
                            .num_seconds()
                            .abs()
                            < 30,
                        "{name}: {text}"
                    );
                }
                _ => {}
            }
        }
    }
}

#[test]
fn idiomatic_format_and_frozen_clock_are_distinct_controls() {
    let default = capture(
        "fern",
        LoggerConfig {
            profile: Profile::Idiomatic,
            ..LoggerConfig::default()
        },
        1,
    );
    assert_eq!(default, b"configuration probe\n");
    let output = Output::memory();
    let mut logger = ConfiguredLogger::with_config(
        "fern",
        LoggerConfig {
            variant: Variant::FixedClock,
            ..LoggerConfig::default()
        },
        output.clone(),
    );
    logger.emit(Level::Info, "first");
    std::thread::sleep(Duration::from_millis(3));
    logger.emit(Level::Info, "second");
    logger.shutdown(2);
    let bytes = output.captured().unwrap();
    let text = std::str::from_utf8(&bytes).unwrap();
    let lines: Vec<_> = text.lines().collect();
    assert_eq!(&lines[0][..23], &lines[1][..23]);
}

#[test]
fn tracing_span_context_is_written() {
    for name in ["tracing", "tracing_async"] {
        let output = Output::memory();
        let mut logger =
            ConfiguredLogger::with_config(name, LoggerConfig::default(), output.clone());
        let dispatch = logger.enter();
        logger.emit_in_span("span probe");
        drop(dispatch);
        logger.shutdown(1);
        let bytes = output.captured().unwrap();
        let text = std::str::from_utf8(&bytes).unwrap();
        assert!(
            text.contains("request")
                && text.contains("request_id=123")
                && text.contains("span probe"),
            "{text}"
        );
    }
}

struct GatedWriter {
    started: Arc<AtomicBool>,
    release: Arc<AtomicBool>,
}
impl Write for GatedWriter {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.started.store(true, Ordering::Release);
        while !self.release.load(Ordering::Acquire) {
            std::thread::yield_now();
        }
        Ok(bytes.len())
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

#[test]
fn native_overflow_is_reported_as_loss_not_successful_throughput() {
    for (name, offered) in [
        ("slog_async", 2048),
        ("tracing_async", 128_050),
        ("ftlog", 100_050),
    ] {
        let started = Arc::new(AtomicBool::new(false));
        let release = Arc::new(AtomicBool::new(false));
        let output = Output::writer(GatedWriter {
            started: Arc::clone(&started),
            release: Arc::clone(&release),
        });
        let mut logger = ConfiguredLogger::with_config(
            name,
            LoggerConfig {
                profile: Profile::Idiomatic,
                ..LoggerConfig::default()
            },
            output,
        );
        let dispatch = logger.enter();
        logger.emit(Level::Info, "overflow probe");
        let deadline = Instant::now() + Duration::from_secs(10);
        while !started.load(Ordering::Acquire) {
            if Instant::now() > deadline {
                release.store(true, Ordering::Release);
                panic!("worker did not start: {name}");
            }
            std::thread::yield_now();
        }
        for _ in 1..offered {
            logger.emit(Level::Info, "overflow probe");
        }
        release.store(true, Ordering::Release);
        drop(dispatch);
        let report = logger.shutdown(offered);
        assert!(report.dropped > 0, "overflow not observed for {name}");
        assert_eq!(report.delivered + report.dropped, offered);
        assert_eq!(
            report.output_records,
            report.delivered + report.control_records
        );
    }
}

#[test]
fn failed_sink_writes_are_not_counted_as_delivered() {
    struct Broken;
    impl Write for Broken {
        fn write(&mut self, _: &[u8]) -> io::Result<usize> {
            Err(io::Error::other("test failure"))
        }
        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }
    let stats = Arc::new(log_benchmark::metrics::MessageStats::new());
    let mut writer = CountingWriter::to(Arc::clone(&stats), Output::writer(Broken));
    assert!(writer.write_all(b"record\n").is_err());
    assert_eq!(stats.get_total_messages(), 0);
    assert_eq!(stats.get_total_bytes(), 0);
    assert_eq!(stats.sink_errors.load(Ordering::Acquire), 1);
}

#[test]
fn cli_uses_shared_configuration_and_validates_files() {
    let directory = temporary_path();
    let result = std::process::Command::new(env!("CARGO_BIN_EXE_log_benchmark"))
        .args([
            "--logger",
            "all",
            "--output",
            "file",
            "--count",
            "7",
            "--directory",
        ])
        .arg(&directory)
        .output()
        .unwrap();
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    assert_eq!(std::fs::read_dir(&directory).unwrap().count(), 10);
    for file in std::fs::read_dir(&directory).unwrap() {
        let text = std::fs::read_to_string(file.unwrap().path()).unwrap();
        assert_eq!(text.matches("Example log message").count(), 7);
    }
    std::fs::remove_dir_all(directory).unwrap();
}
