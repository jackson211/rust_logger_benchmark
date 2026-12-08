//! Shared configuration used by the CLI, benchmarks and file/capture tests.
use super::config::Clock;
use super::{CountingWriter, LoggerConfig, Output, Profile, Variant};
use crate::metrics::MessageStats;
#[cfg(test)]
use chrono::Utc;
use chrono::{Local, Offset};
use log::{Level, Log};
use log4rs::{
    append::Append,
    config::{Appender, Config, Root},
    encode::{pattern::PatternEncoder, writer::simple::SimpleWriter, Encode},
};
use slog::{o, Drain};
use std::{
    fmt,
    io::Write,
    sync::{atomic::Ordering, Arc},
};

pub const BATCH_SIZE: usize = 1024;
pub const SYNC_LOGGERS: &[&str] = &["fern", "log4rs", "env_logger", "slog", "tracing", "rasant"];
pub const ASYNC_LOGGERS: &[&str] = &["slog_async", "tracing_async", "ftlog", "rasant_async"];

enum Backend {
    Facade(Box<dyn Log>),
    Slog(slog::Logger),
    Tracing(tracing::Dispatch),
    Rasant(rasant::Logger),
}
pub struct BenchLogger {
    backend: Backend,
    threshold: Level,
    pub config: LoggerConfig,
    name: String,
    pub output: Output,
    pub stats: Arc<MessageStats>,
    _slog_guard: Option<slog_async::AsyncGuard>,
    _tracing_guard: Option<tracing_appender::non_blocking::WorkerGuard>,
    tracing_errors: Option<tracing_appender::non_blocking::ErrorCounter>,
}

#[derive(Debug, Clone, Copy, Default)]
pub struct DeliveryReport {
    pub attempted: usize,
    pub delivered: usize,
    pub dropped: usize,
    pub output_records: usize,
    pub control_records: usize,
    pub bytes: usize,
}

#[derive(Debug)]
struct CountingAppender {
    writer: CountingWriter,
    encoder: PatternEncoder,
}
impl Append for CountingAppender {
    fn append(&self, record: &log::Record<'_>) -> anyhow::Result<()> {
        self.encoder
            .encode(&mut SimpleWriter(self.writer.clone()), record)?;
        Ok(())
    }
    fn flush(&self) {}
}

// Count native slog overflow notices separately from application records.
struct ObserveSlog<D> {
    drain: D,
    stats: Arc<MessageStats>,
}
impl<D: Drain<Ok = (), Err = slog::Never>> Drain for ObserveSlog<D> {
    type Ok = ();
    type Err = slog::Never;
    fn log(&self, record: &slog::Record<'_>, values: &slog::OwnedKVList) -> Result<(), Self::Err> {
        self.drain.log(record, values)?;
        if record.tag() == "slog-async" {
            self.stats.control_records.fetch_add(1, Ordering::Release);
        }
        Ok(())
    }
}

struct FtFormat {
    metadata: bool,
}
impl ftlog::FtLogFormat for FtFormat {
    fn msg(&self, record: &log::Record<'_>) -> Box<dyn Send + Sync + fmt::Display> {
        if self.metadata {
            Box::new(format!(
                "{} {} {}:{} {}",
                record.level(),
                record.target(),
                record.file().unwrap_or(""),
                record.line().unwrap_or(0),
                record.args()
            ))
        } else {
            Box::new(format!("{} {}", record.level(), record.args()))
        }
    }
}

fn tracing_dispatch<W>(config: LoggerConfig, writer: W) -> tracing::Dispatch
where
    W: for<'a> tracing_subscriber::fmt::MakeWriter<'a> + Send + Sync + 'static,
{
    let level = match config.threshold {
        Level::Trace => tracing::Level::TRACE,
        Level::Debug => tracing::Level::DEBUG,
        Level::Info => tracing::Level::INFO,
        Level::Warn => tracing::Level::WARN,
        Level::Error => tracing::Level::ERROR,
    };
    let metadata = config.variant == Variant::Metadata;
    let builder = tracing_subscriber::fmt()
        .with_max_level(level)
        .with_writer(writer)
        .with_target(metadata || config.profile == Profile::Idiomatic)
        .with_file(metadata)
        .with_line_number(metadata)
        .with_ansi(config.variant == Variant::Ansi || config.profile == Profile::Idiomatic);
    if config.profile == Profile::Normalized {
        tracing::Dispatch::new(builder.with_timer(Clock::new(config)).finish())
    } else {
        tracing::Dispatch::new(builder.finish())
    }
}

impl BenchLogger {
    pub fn new(name: &str) -> Self {
        Self::with_config(name, LoggerConfig::default(), Output::Discard)
    }
    pub fn with_level(name: &str, threshold: Level) -> Self {
        Self::with_config(
            name,
            LoggerConfig {
                threshold,
                ..LoggerConfig::default()
            },
            Output::Discard,
        )
    }
    pub fn with_config(name: &str, config: LoggerConfig, output: Output) -> Self {
        config.validate(name);
        log::set_max_level(log::LevelFilter::Trace);
        let threshold = config.threshold;
        let normalized = config.profile == Profile::Normalized;
        let metadata = config.variant == Variant::Metadata;
        let stats = Arc::new(MessageStats::new());
        let writer = CountingWriter::to(Arc::clone(&stats), output.clone());
        let clock = Clock::new(config);
        let mut slog_guard = None;
        let mut tracing_guard = None;
        let mut tracing_errors = None;
        let backend = match name {
            "fern" => {
                let mut builder = fern::Dispatch::new().level(threshold.to_level_filter());
                if normalized {
                    builder = builder.format(move |out, message, record| {
                        if metadata {
                            out.finish(format_args!(
                                "{} [{}] {} {}:{} {}",
                                clock,
                                record.level(),
                                record.target(),
                                record.file().unwrap_or(""),
                                record.line().unwrap_or(0),
                                message
                            ));
                        } else {
                            out.finish(format_args!("{} [{}] {}", clock, record.level(), message));
                        }
                    });
                }
                Backend::Facade(
                    builder
                        .chain(Box::new(writer) as Box<dyn Write + Send>)
                        .into_log()
                        .1,
                )
            }
            "log4rs" => {
                let encoder = if normalized {
                    let pattern = if config.variant == Variant::NoTimestamp {
                        String::new()
                    } else {
                        format!(
                            "{{d({})({})}} ",
                            config.chrono_pattern(),
                            if config.variant == Variant::LocalDetected {
                                "local"
                            } else {
                                "utc"
                            }
                        )
                    };
                    PatternEncoder::new(&format!(
                        "{}[{{l}}] {}{{m}}{{n}}",
                        pattern,
                        if metadata { "{t} {f}:{L} " } else { "" }
                    ))
                } else {
                    PatternEncoder::default()
                };
                let config = Config::builder()
                    .appender(
                        Appender::builder()
                            .build("counter", Box::new(CountingAppender { writer, encoder })),
                    )
                    .build(
                        Root::builder()
                            .appender("counter")
                            .build(threshold.to_level_filter()),
                    )
                    .expect("valid log4rs configuration");
                Backend::Facade(Box::new(log4rs::Logger::new(config)))
            }
            "env_logger" => {
                let mut builder = env_logger::Builder::new();
                builder
                    .filter_level(threshold.to_level_filter())
                    .target(env_logger::Target::Pipe(Box::new(writer)));
                if normalized {
                    builder.write_style(env_logger::WriteStyle::Never).format(
                        move |buf, record| {
                            if metadata {
                                writeln!(
                                    buf,
                                    "{} [{}] {} {}:{} {}",
                                    clock,
                                    record.level(),
                                    record.target(),
                                    record.file().unwrap_or(""),
                                    record.line().unwrap_or(0),
                                    record.args()
                                )
                            } else {
                                writeln!(buf, "{} [{}] {}", clock, record.level(), record.args())
                            }
                        },
                    );
                }
                Backend::Facade(Box::new(builder.build()))
            }
            "slog" | "slog_async" => {
                let mut builder =
                    slog_term::FullFormat::new(slog_term::PlainSyncDecorator::new(writer));
                if normalized {
                    builder = builder.use_custom_timestamp(move |out| write!(out, "{clock}"));
                }
                if metadata {
                    builder = builder.use_file_location();
                }
                let drain = ObserveSlog {
                    drain: builder.build().fuse(),
                    stats: Arc::clone(&stats),
                }
                .fuse();
                let threshold = match threshold {
                    Level::Trace => slog::Level::Trace,
                    Level::Debug => slog::Level::Debug,
                    Level::Info => slog::Level::Info,
                    Level::Warn => slog::Level::Warning,
                    Level::Error => slog::Level::Error,
                };
                let logger = if name == "slog_async" {
                    let builder = slog_async::Async::new(drain);
                    let builder = if normalized {
                        builder
                            .chan_size(config.batch_size)
                            .overflow_strategy(slog_async::OverflowStrategy::Block)
                    } else {
                        builder
                    };
                    let (drain, guard) = builder.build_with_guard();
                    slog_guard = Some(guard);
                    slog::Logger::root(drain.filter_level(threshold).fuse(), o!())
                } else {
                    slog::Logger::root(drain.filter_level(threshold).fuse(), o!())
                };
                Backend::Slog(if metadata {
                    logger.new(o!("target" => "comparison"))
                } else {
                    logger
                })
            }
            "tracing" | "tracing_async" => {
                let dispatch = if name == "tracing_async" {
                    let builder = tracing_appender::non_blocking::NonBlockingBuilder::default();
                    let builder = if normalized {
                        builder.buffered_lines_limit(config.batch_size).lossy(false)
                    } else {
                        builder
                    };
                    let (non_blocking, guard) = builder.finish(writer);
                    tracing_errors = Some(non_blocking.error_counter());
                    tracing_guard = Some(guard);
                    tracing_dispatch(config, non_blocking)
                } else {
                    tracing_dispatch(config, move || writer.clone())
                };
                Backend::Tracing(dispatch)
            }
            "ftlog" => {
                let mut builder = ftlog::builder()
                    .max_log_level(threshold.to_level_filter())
                    .root_log_level(threshold.to_level_filter())
                    .root(writer);
                if normalized {
                    builder = builder
                        .bounded(config.batch_size, true)
                        .utc()
                        .time_format(
                            time::format_description::parse_owned::<1>(config.time_pattern())
                                .unwrap(),
                        )
                        .format(FtFormat { metadata });
                    if config.variant == Variant::LocalDetected {
                        builder = builder.local_timezone();
                    }
                    if config.variant == Variant::LocalFixed {
                        builder = builder.fixed_timezone(
                            time::UtcOffset::from_whole_seconds(
                                Local::now().offset().fix().local_minus_utc(),
                            )
                            .unwrap(),
                        );
                    }
                }
                Backend::Facade(Box::new(builder.build().expect("ftlog worker")))
            }
            "rasant" | "rasant_async" => {
                let mut logger = rasant::Logger::new();
                let mut formatter_cfg = rasant::FormatterConfig::default();
                if normalized {
                    let timezone = if config.variant == Variant::LocalDetected {
                        rasant::TimeTimezone::Local
                    } else {
                        rasant::TimeTimezone::Utc
                    };
                    let precision = match config.variant {
                        Variant::Seconds => rasant::TimePrecision::Seconds,
                        Variant::Nanoseconds => rasant::TimePrecision::Nanoseconds,
                        _ => rasant::TimePrecision::Milliseconds,
                    };
                    formatter_cfg.time_format = rasant::TimeFormat::DateTime(timezone, precision);
                    formatter_cfg.format = if config.variant == Variant::Ansi {
                        rasant::OutputFormat::ColorCompact
                    } else {
                        rasant::OutputFormat::Compact
                    };
                }
                logger.add_sink(rasant::sink::io::IO::new(rasant::sink::io::IOConfig {
                    out: Some(writer),
                    buffered: !normalized,
                    delimiter_after_write: true,
                    formatter_cfg,
                    ..rasant::sink::io::IOConfig::default()
                }));
                logger.set_async(name == "rasant_async");
                logger.set_level(match threshold {
                    Level::Trace => rasant::Level::Trace,
                    Level::Debug => rasant::Level::Debug,
                    Level::Info => rasant::Level::Info,
                    Level::Warn => rasant::Level::Warning,
                    Level::Error => rasant::Level::Error,
                });
                Backend::Rasant(logger)
            }
            _ => panic!("unknown logger: {name}"),
        };
        Self {
            backend,
            threshold,
            config,
            name: name.to_owned(),
            output,
            stats,
            _slog_guard: slog_guard,
            _tracing_guard: tracing_guard,
            tracing_errors,
        }
    }

    pub fn accepts(&self, level: Level) -> bool {
        level <= self.threshold
    }

    /// Set tracing dispatch once, outside each timed sample.
    pub fn enter(&self) -> Option<tracing::dispatcher::DefaultGuard> {
        match &self.backend {
            Backend::Tracing(dispatch) => Some(tracing::dispatcher::set_default(dispatch)),
            _ => None,
        }
    }

    pub fn emit(&mut self, level: Level, message: &str) {
        match &mut self.backend {
            Backend::Facade(logger) => {
                log::log!(logger: logger.as_ref(), target: "comparison", level, "{}", message)
            }
            Backend::Slog(logger) => match level {
                Level::Trace => slog::trace!(logger, "{}", message),
                Level::Debug => slog::debug!(logger, "{}", message),
                Level::Info => slog::info!(logger, "{}", message),
                Level::Warn => slog::warn!(logger, "{}", message),
                Level::Error => slog::error!(logger, "{}", message),
            },
            Backend::Tracing(_) => match level {
                Level::Trace => tracing::trace!("{}", message),
                Level::Debug => tracing::debug!("{}", message),
                Level::Info => tracing::info!("{}", message),
                Level::Warn => tracing::warn!("{}", message),
                Level::Error => tracing::error!("{}", message),
            },
            Backend::Rasant(logger) => {
                let level = match level {
                    Level::Trace => rasant::Level::Trace,
                    Level::Debug => rasant::Level::Debug,
                    Level::Info => rasant::Level::Info,
                    Level::Warn => rasant::Level::Warning,
                    Level::Error => rasant::Level::Error,
                };
                if self.config.variant == Variant::Metadata {
                    logger.log_with(
                        level,
                        message,
                        [
                            ("target", rasant::Value::from("comparison")),
                            ("file", rasant::Value::from(file!())),
                            ("line", rasant::Value::from(line!())),
                        ],
                    );
                } else {
                    logger.log(level, message);
                }
            }
        }
    }

    pub fn emit_structured(&mut self, message: &str) {
        match &mut self.backend {
            Backend::Slog(logger) => {
                slog::info!(logger, "{}", message; "foo" => "xyz", "bar" => 123)
            }
            Backend::Tracing(_) => tracing::info!(foo = "xyz", bar = 123, "{}", message),
            Backend::Rasant(logger) => {
                rasant::info!(logger, message, foo = "xyz", bar = 123);
            }
            _ => panic!("structured workload is only defined for slog, tracing and Rasant"),
        }
    }

    pub fn set_fixed_fields(&mut self) {
        match &mut self.backend {
            Backend::Rasant(logger) => {
                rasant::set!(logger, foo = "xyz", bar = 123);
            }
            _ => panic!("fixed-field workload is only defined for Rasant"),
        }
    }

    pub fn emit_in_span(&mut self, message: &str) {
        assert!(
            matches!(self.backend, Backend::Tracing(_)),
            "spans require tracing"
        );
        let span = tracing::info_span!("request", request_id = 123);
        let _entered = span.enter();
        tracing::info!("{}", message);
    }

    /// End a fresh logger's workload and join/drain native workers before accounting.
    /// Idiomatic lossy modes are measured only through this lifecycle path.
    pub fn shutdown(mut self, attempted: usize) -> DeliveryReport {
        if self.config.profile == Profile::Normalized {
            self.finish(attempted);
        } else {
            match &mut self.backend {
                Backend::Facade(logger) => logger.flush(), // ftlog's blocking barrier
                Backend::Rasant(logger) => {
                    logger.flush();
                    self.stats.wait_for_messages(attempted);
                }
                _ => {}
            }
        }
        // Rasant logs its async-mode teardown at TRACE. Workload delivery has
        // completed; silence configuration diagnostics before dropping it.
        if let Backend::Rasant(logger) = &mut self.backend {
            logger.disable();
        }
        let Self {
            backend,
            stats,
            output,
            config,
            name,
            _slog_guard,
            _tracing_guard,
            tracing_errors,
            ..
        } = self;
        drop(backend);
        drop(_slog_guard); // slog joins its worker, including overflow notices
        drop(_tracing_guard);
        if let Some(errors) = tracing_errors {
            let dropped = errors.dropped_lines();
            assert!(dropped <= attempted);
            stats.wait_for_messages(attempted - dropped);
        }
        output.flush().expect("flush output destination");
        assert_eq!(
            stats.sink_errors.load(Ordering::Acquire),
            0,
            "output I/O failed"
        );
        let output_records = stats.get_total_messages();
        let control_records = stats.control_records.load(Ordering::Acquire);
        let delivered = output_records
            .checked_sub(control_records)
            .expect("invalid control record count");
        assert!(
            delivered <= attempted,
            "extra application records from {name}"
        );
        if config.profile == Profile::Normalized
            || !matches!(name.as_str(), "slog_async" | "tracing_async" | "ftlog")
        {
            assert_eq!(
                delivered, attempted,
                "missing application records from {name}"
            );
        }
        let bytes = stats.get_total_bytes();
        DeliveryReport {
            attempted,
            delivered,
            dropped: attempted - delivered,
            output_records,
            control_records,
            bytes,
        }
    }

    pub fn finish(&mut self, expected: usize) {
        assert_eq!(
            self.config.profile,
            Profile::Normalized,
            "idiomatic workloads must use shutdown accounting"
        );
        match &mut self.backend {
            Backend::Facade(logger) => logger.flush(),
            Backend::Rasant(logger) => {
                logger.flush();
            }
            _ => {}
        }
        // Rasant's async flush only enqueues a request; acknowledge at the sink.
        self.stats.wait_for_messages(expected);
        self.output.flush().expect("flush output destination");
        assert_eq!(
            self.stats.sink_errors.load(Ordering::Acquire),
            0,
            "output I/O failed"
        );
        if let Some(errors) = &self.tracing_errors {
            assert_eq!(errors.dropped_lines(), 0, "tracing dropped output");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn all_names() -> impl Iterator<Item = &'static str> {
        SYNC_LOGGERS.iter().chain(ASYNC_LOGGERS).copied()
    }

    #[test]
    fn each_local_logger_writes_only_to_its_own_sink() {
        let mut loggers: Vec<_> = all_names().map(BenchLogger::new).collect();
        for index in 0..loggers.len() {
            let logger = &mut loggers[index];
            let _dispatch = logger.enter();
            logger.emit(Level::Info, "routing probe");
            logger.finish(1);
            for (other, logger) in loggers.iter().enumerate() {
                assert_eq!(
                    logger.stats.get_total_messages(),
                    usize::from(other <= index)
                );
            }
        }
    }

    #[test]
    fn every_backend_filters_and_emits_all_five_levels() {
        for name in all_names() {
            let mut logger = BenchLogger::new(name);
            let _dispatch = logger.enter();
            logger.emit(Level::Trace, "must not appear");
            logger.emit(Level::Debug, "must not appear");
            logger.emit(Level::Info, "enabled probe");
            logger.finish(1); // Also establishes a delivery barrier after filtered calls.
            let output = logger.stats.output.lock().unwrap();
            assert!(
                !String::from_utf8_lossy(&output).contains("must not appear"),
                "{name}"
            );
            drop(output);
            drop(_dispatch);

            let mut logger = BenchLogger::with_level(name, Level::Trace);
            let _dispatch = logger.enter();
            for level in [
                Level::Trace,
                Level::Debug,
                Level::Info,
                Level::Warn,
                Level::Error,
            ] {
                logger.emit(level, "level probe");
            }
            logger.finish(5);
            let output = logger.stats.output.lock().unwrap();
            let text = std::str::from_utf8(&output).unwrap();
            assert_eq!(text.matches("level probe").count(), 5, "{name}");
            assert!(!text.contains('\x1b'), "ANSI output from {name}");
            for line in text.lines() {
                let timestamp =
                    chrono::NaiveDateTime::parse_from_str(&line[..23], "%Y-%m-%d %H:%M:%S%.3f")
                        .unwrap_or_else(|e| panic!("{name}: {e}: {line}"));
                assert!(
                    (timestamp.and_utc() - Utc::now()).num_seconds().abs() < 30,
                    "non-UTC timestamp from {name}"
                );
            }
        }
    }

    #[test]
    fn async_backends_deliver_beyond_queue_capacity_without_loss() {
        for name in ASYNC_LOGGERS {
            let mut logger = BenchLogger::new(name);
            let _dispatch = logger.enter();
            let count = BATCH_SIZE * 8 + 17;
            for sequence in 0..count {
                logger.emit(Level::Info, &format!("queued probe {sequence}"));
            }
            logger.finish(count);
            let output = logger.stats.output.lock().unwrap();
            let text = std::str::from_utf8(&output).unwrap();
            let received: Vec<usize> = text
                .lines()
                .map(|line| line.split_once("queued probe ").unwrap().1.parse().unwrap())
                .collect();
            assert_eq!(
                received,
                (0..count).collect::<Vec<_>>(),
                "missing, duplicate or reordered records from {name}"
            );
            assert!(!text.contains("dropped"), "{name}");
        }
    }

    #[test]
    fn structured_fields_are_present_in_every_supported_backend() {
        for name in [
            "slog",
            "tracing",
            "rasant",
            "slog_async",
            "tracing_async",
            "rasant_async",
        ] {
            let mut logger = BenchLogger::new(name);
            let _dispatch = logger.enter();
            logger.emit_structured("structured probe");
            logger.finish(1);
            let output = logger.stats.output.lock().unwrap();
            let text = std::str::from_utf8(&output).unwrap();
            for field in ["structured probe", "foo", "xyz", "bar", "123"] {
                assert!(text.contains(field), "{name} missing {field}: {text}");
            }
        }
        for name in ["rasant", "rasant_async"] {
            let mut logger = BenchLogger::new(name);
            logger.set_fixed_fields();
            logger.emit(Level::Info, "fixed probe");
            logger.finish(1);
            let output = logger.stats.output.lock().unwrap();
            let text = std::str::from_utf8(&output).unwrap();
            assert!(text.contains("xyz") && text.contains("123"));
        }
    }

    #[test]
    fn synchronous_rasant_is_unbuffered() {
        let mut logger = BenchLogger::new("rasant");
        logger.emit(Level::Info, "immediate probe");
        assert_eq!(logger.stats.get_total_messages(), 1);
    }
}
