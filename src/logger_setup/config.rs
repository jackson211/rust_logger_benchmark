use chrono::{DateTime, FixedOffset, Local, Offset, Utc};
use std::fmt;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Profile {
    Normalized,
    Idiomatic,
}
impl Profile {
    pub fn name(self) -> &'static str {
        match self {
            Self::Normalized => "normalized",
            Self::Idiomatic => "idiomatic",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Variant {
    Baseline,
    Metadata,
    Ansi,
    LocalDetected,
    LocalFixed,
    Seconds,
    Nanoseconds,
    NoTimestamp,
    FixedClock,
}
impl Variant {
    pub const ALL: &'static [Self] = &[
        Self::Baseline,
        Self::Metadata,
        Self::Ansi,
        Self::LocalDetected,
        Self::LocalFixed,
        Self::Seconds,
        Self::Nanoseconds,
        Self::NoTimestamp,
        Self::FixedClock,
    ];
    pub fn name(self) -> &'static str {
        match self {
            Self::Baseline => "baseline",
            Self::Metadata => "metadata",
            Self::Ansi => "ansi",
            Self::LocalDetected => "local_detected",
            Self::LocalFixed => "local_fixed",
            Self::Seconds => "seconds",
            Self::Nanoseconds => "nanoseconds",
            Self::NoTimestamp => "no_timestamp",
            Self::FixedClock => "fixed_clock_control",
        }
    }
    pub fn supported(self, name: &str) -> bool {
        match self {
            Self::LocalDetected => name != "ftlog",
            Self::Ansi => matches!(
                name,
                "tracing" | "tracing_async" | "rasant" | "rasant_async"
            ),
            Self::FixedClock => matches!(
                name,
                "fern" | "env_logger" | "slog" | "slog_async" | "tracing" | "tracing_async"
            ),
            Self::LocalFixed => !matches!(name, "log4rs" | "rasant" | "rasant_async"),
            Self::NoTimestamp => !matches!(name, "rasant" | "rasant_async"),
            _ => true,
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct LoggerConfig {
    pub profile: Profile,
    pub threshold: log::Level,
    pub variant: Variant,
    pub batch_size: usize,
}
impl Default for LoggerConfig {
    fn default() -> Self {
        Self {
            profile: Profile::Normalized,
            threshold: log::Level::Info,
            variant: Variant::Baseline,
            batch_size: super::BATCH_SIZE,
        }
    }
}
impl LoggerConfig {
    pub fn validate(self, name: &str) {
        assert!(
            (1..=65_536).contains(&self.batch_size),
            "batch size must be 1..=65536"
        );
        assert!(
            self.variant.supported(name),
            "{} is unsupported for {name}",
            self.variant.name()
        );
        assert!(
            self.profile == Profile::Normalized || self.variant == Variant::Baseline,
            "variants require normalized profile"
        );
    }
    pub fn chrono_pattern(self) -> &'static str {
        match self.variant {
            Variant::Seconds => "%Y-%m-%d %H:%M:%S",
            Variant::Nanoseconds => "%Y-%m-%d %H:%M:%S%.9f",
            Variant::NoTimestamp => "",
            _ => "%Y-%m-%d %H:%M:%S%.3f",
        }
    }
    pub fn time_pattern(self) -> &'static str {
        match self.variant {
            Variant::Seconds => "[year]-[month]-[day] [hour]:[minute]:[second]",
            Variant::Nanoseconds => {
                "[year]-[month]-[day] [hour]:[minute]:[second].[subsecond digits:9]"
            }
            Variant::NoTimestamp => "",
            _ => "[year]-[month]-[day] [hour]:[minute]:[second].[subsecond digits:3]",
        }
    }
}

/// FixedClock is a synthetic control, not a production cached-clock claim.
#[derive(Clone, Copy)]
pub(crate) struct Clock {
    config: LoggerConfig,
    fixed: DateTime<Utc>,
    offset: FixedOffset,
}
impl Clock {
    pub fn new(config: LoggerConfig) -> Self {
        let offset = if config.variant == Variant::LocalFixed {
            Local::now().offset().fix()
        } else {
            FixedOffset::east_opt(0).unwrap()
        };
        Self {
            config,
            fixed: Utc::now(),
            offset,
        }
    }
}
impl fmt::Display for Clock {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.config.variant == Variant::NoTimestamp {
            return Ok(());
        }
        let now = if self.config.variant == Variant::FixedClock {
            self.fixed
        } else {
            Utc::now()
        };
        match self.config.variant {
            Variant::LocalDetected => write!(
                f,
                "{} {}",
                now.with_timezone(&Local)
                    .format(self.config.chrono_pattern()),
                now.with_timezone(&Local).format("%z")
            ),
            Variant::LocalFixed => write!(
                f,
                "{} {}",
                now.with_timezone(&self.offset)
                    .format(self.config.chrono_pattern()),
                self.offset
            ),
            _ => write!(f, "{}", now.format(self.config.chrono_pattern())),
        }
    }
}
impl tracing_subscriber::fmt::time::FormatTime for Clock {
    fn format_time(&self, writer: &mut tracing_subscriber::fmt::format::Writer<'_>) -> fmt::Result {
        write!(writer, "{self}")
    }
}
