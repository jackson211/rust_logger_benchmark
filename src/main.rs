use log::Level;
use log_benchmark::logger_setup::{
    ConfiguredLogger, LoggerConfig, Output, Profile, Variant, ASYNC_LOGGERS, SYNC_LOGGERS,
};
use std::{error::Error, path::PathBuf};

fn main() -> Result<(), Box<dyn Error>> {
    let mut name = String::from("all");
    let mut config = LoggerConfig::default();
    let mut destination = String::from("stdout");
    let mut directory = PathBuf::from("target/demo-logs");
    let mut count = 1usize;
    let mut structured = false;
    let mut span = false;
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--logger" => name = args.next().ok_or("--logger needs a name or all")?,
            "--profile" => {
                config.profile = match args.next().as_deref() {
                    Some("normalized") => Profile::Normalized,
                    Some("idiomatic") => Profile::Idiomatic,
                    _ => return Err("--profile needs normalized or idiomatic".into()),
                }
            }
            "--output" => {
                destination = args
                    .next()
                    .ok_or("--output needs stdout, discard, memory or file")?
            }
            "--directory" => directory = args.next().ok_or("--directory needs a path")?.into(),
            "--count" => count = args.next().ok_or("--count needs a number")?.parse()?,
            "--batch-size" => {
                config.batch_size = args.next().ok_or("--batch-size needs a number")?.parse()?
            }
            "--threshold" => {
                config.threshold = args.next().ok_or("--threshold needs a level")?.parse()?
            }
            "--variant" => {
                let value = args.next().ok_or("--variant needs a name")?;
                config.variant = *Variant::ALL
                    .iter()
                    .find(|v| v.name() == value)
                    .ok_or("unknown variant")?;
            }
            "--structured" => structured = true,
            "--span" => span = true,
            "--help" => {
                println!("Usage: cargo run -- [--logger NAME|all] [--profile normalized|idiomatic] [--output stdout|discard|memory|file] [--directory PATH] [--count N] [--batch-size N] [--threshold LEVEL] [--variant NAME] [--structured|--span]\nVariants: {}", Variant::ALL.iter().map(|v| v.name()).collect::<Vec<_>>().join(", "));
                return Ok(());
            }
            _ => return Err(format!("unknown argument: {arg}").into()),
        }
    }
    if !(1..=1_000_000).contains(&count) {
        return Err("--count must be 1..=1000000".into());
    }
    if !(1..=65_536).contains(&config.batch_size) {
        return Err("--batch-size must be 1..=65536".into());
    }
    if config.profile == Profile::Idiomatic && config.variant != Variant::Baseline {
        return Err("variants require normalized profile".into());
    }
    if structured && span {
        return Err("choose either --structured or --span".into());
    }
    let names: Vec<_> = SYNC_LOGGERS
        .iter()
        .chain(ASYNC_LOGGERS)
        .copied()
        .filter(|n| name == "all" || *n == name)
        .collect();
    if names.is_empty() {
        return Err(format!("unknown logger: {name}").into());
    }
    let all_selected = name == "all";
    for name in names {
        if !config.variant.supported(name)
            || (span && !name.starts_with("tracing"))
            || (structured
                && !matches!(
                    name,
                    "slog" | "slog_async" | "tracing" | "tracing_async" | "rasant" | "rasant_async"
                ))
        {
            if !all_selected {
                return Err(format!("unsupported combination for {name}").into());
            }
            eprintln!("Skipping unsupported combination: {name}");
            continue;
        }
        let output = match destination.as_str() {
            "stdout" => Output::Stdout,
            "discard" => Output::Discard,
            "memory" => Output::memory(),
            "file" => {
                std::fs::create_dir_all(&directory)?;
                Output::file(directory.join(format!("{name}-{}.log", config.profile.name())))?
            }
            _ => return Err("--output needs stdout, discard, memory or file".into()),
        };
        let mut logger = ConfiguredLogger::with_config(name, config, output.clone());
        let dispatch = logger.enter();
        for _ in 0..count {
            if span {
                logger.emit_in_span("Example log message");
            } else if structured {
                logger.emit_structured("Example log message");
            } else {
                logger.emit(Level::Info, "Example log message");
            }
        }
        drop(dispatch);
        let report = logger.shutdown(if Level::Info <= config.threshold {
            count
        } else {
            0
        });
        output.verify_size(report.bytes);
        if let Some(bytes) = output.captured() {
            print!("{}", String::from_utf8_lossy(&bytes));
        }
        eprintln!(
            "{name}/{}: delivered={}/{} dropped={} control_records={} output_bytes={}",
            config.profile.name(),
            report.delivered,
            report.attempted,
            report.dropped,
            report.control_records,
            report.bytes
        );
    }
    Ok(())
}
