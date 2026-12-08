use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

#[derive(Debug)]
pub struct MessageStats {
    pub total_messages: AtomicUsize,
    pub total_bytes: AtomicUsize,
    pub control_records: AtomicUsize,
    pub sink_errors: AtomicUsize,
    #[cfg(test)]
    pub(crate) output: std::sync::Mutex<Vec<u8>>,
}

impl MessageStats {
    pub fn new() -> Self {
        Self {
            total_messages: AtomicUsize::new(0),
            total_bytes: AtomicUsize::new(0),
            control_records: AtomicUsize::new(0),
            sink_errors: AtomicUsize::new(0),
            #[cfg(test)]
            output: std::sync::Mutex::new(Vec::new()),
        }
    }

    /// Count newline-terminated records, including fragmented and batched writes.
    pub fn record_write(&self, bytes: &[u8]) {
        #[cfg(test)]
        self.output.lock().unwrap().extend_from_slice(bytes);
        self.total_bytes.fetch_add(bytes.len(), Ordering::Relaxed);
        self.total_messages.fetch_add(
            bytes.iter().filter(|&&b| b == b'\n').count(),
            Ordering::Release,
        );
    }

    pub fn get_total_messages(&self) -> usize {
        self.total_messages.load(Ordering::Acquire)
    }

    pub fn get_total_bytes(&self) -> usize {
        self.total_bytes.load(Ordering::Relaxed)
    }

    /// Completion means the unbuffered counting sink accepted every record.
    pub fn wait_for_messages(&self, expected: usize) {
        let deadline = Instant::now() + Duration::from_secs(30);
        while self.get_total_messages() < expected {
            assert!(
                Instant::now() < deadline,
                "delivery timeout: expected {expected} records, received {}",
                self.get_total_messages()
            );
            std::thread::yield_now();
        }
        assert_eq!(
            self.get_total_messages(),
            expected,
            "unexpected extra records"
        );
    }
}

impl Default for MessageStats {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::logger_setup::CountingWriter;
    use std::{io::Write, sync::Arc};

    #[test]
    fn counts_records_across_fragmented_and_batched_writes() {
        let stats = Arc::new(MessageStats::new());
        let mut writer = CountingWriter::new(Arc::clone(&stats));
        writer.write_all(b"par").unwrap();
        assert_eq!(stats.get_total_messages(), 0);
        writer.write_all(b"tial\none\ntwo\n").unwrap();
        assert_eq!(stats.get_total_messages(), 3);
        assert_eq!(stats.get_total_bytes(), b"partial\none\ntwo\n".len());
    }
}
