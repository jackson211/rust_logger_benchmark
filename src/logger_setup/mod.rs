// src/logger_setup/mod.rs

// Declare modules
pub mod benchmark_setups;
pub mod config;
pub mod output;

// Re-export public items for easier use
// Common utilities
pub use config::{LoggerConfig, Profile, Variant};
pub use output::{CountingWriter, Output};

// Benchmark setup functions
pub use benchmark_setups::{BenchLogger as ConfiguredLogger, DeliveryReport};
pub use benchmark_setups::{BenchLogger, ASYNC_LOGGERS, BATCH_SIZE, SYNC_LOGGERS};
