//! Aggregate output accounting for Criterion runs (including warm-up calls).
use crate::logger_setup::DeliveryReport;
use std::{
    io::{self, Write},
    time::Duration,
};

#[derive(Default)]
pub struct Totals {
    pub calls: usize,
    pub delivered: usize,
    pub dropped: usize,
    pub control_records: usize,
    pub bytes: usize,
    pub elapsed: Duration,
}
impl Totals {
    pub fn add(&mut self, calls: usize, report: DeliveryReport, elapsed: Duration) {
        self.calls += calls;
        self.delivered += report.delivered;
        self.dropped += report.dropped;
        self.control_records += report.control_records;
        self.bytes += report.bytes;
        self.elapsed += elapsed;
    }
    pub fn header(out: &mut impl Write) -> io::Result<()> {
        writeln!(out, "case,profile,sink,metric,batch_size,calls,delivered,dropped,control_records,formatted_bytes,timed_seconds,bytes_per_delivered_record,formatted_bytes_per_second")
    }
    pub fn write(
        &self,
        out: &mut impl Write,
        case: &str,
        profile: &str,
        sink: &str,
        metric: &str,
        batch: usize,
    ) -> io::Result<()> {
        if self.calls == 0 {
            return Ok(());
        }
        let bytes_per_record = if self.delivered > 0 {
            format!("{:.3}", self.bytes as f64 / self.delivered as f64)
        } else {
            String::new()
        };
        // Producer-only timings cannot establish delivered output throughput.
        let rate = if metric != "enqueue" && self.elapsed.as_secs_f64() > 0.0 {
            format!("{:.3}", self.bytes as f64 / self.elapsed.as_secs_f64())
        } else {
            String::new()
        };
        writeln!(out, "{case},{profile},{sink},{metric},{batch},{},{},{},{},{},{:.9},{bytes_per_record},{rate}", self.calls, self.delivered, self.dropped, self.control_records, self.bytes, self.elapsed.as_secs_f64())?;
        out.flush()
    }
}
