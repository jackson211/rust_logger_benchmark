//! Output destinations shared by demos, correctness tests and benchmarks.
use crate::metrics::MessageStats;
use std::{
    fs::File,
    io::{self, Write},
    path::Path,
    sync::{Arc, Mutex},
};

#[derive(Clone)]
pub enum Output {
    Discard,
    Memory(Arc<Mutex<Vec<u8>>>),
    File(Arc<Mutex<File>>),
    Stdout,
    Writer(Arc<Mutex<Box<dyn Write + Send>>>),
}

impl std::fmt::Debug for Output {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.name())
    }
}

impl Output {
    pub fn memory() -> Self {
        Self::Memory(Arc::new(Mutex::new(Vec::new())))
    }
    pub fn file(path: impl AsRef<Path>) -> io::Result<Self> {
        Ok(Self::File(Arc::new(Mutex::new(File::create(path)?))))
    }
    pub fn writer(writer: impl Write + Send + 'static) -> Self {
        Self::Writer(Arc::new(Mutex::new(Box::new(writer))))
    }
    pub fn name(&self) -> &'static str {
        match self {
            Self::Discard => "discard",
            Self::Memory(_) => "memory",
            Self::File(_) => "file",
            Self::Stdout => "stdout",
            Self::Writer(_) => "custom",
        }
    }
    pub fn captured(&self) -> Option<Vec<u8>> {
        match self {
            Self::Memory(bytes) => Some(bytes.lock().unwrap().clone()),
            _ => None,
        }
    }
    pub fn file_size(&self) -> io::Result<Option<u64>> {
        match self {
            Self::File(file) => Ok(Some(file.lock().unwrap().metadata()?.len())),
            _ => Ok(None),
        }
    }
    pub fn verify_size(&self, expected: usize) {
        if let Some(size) = self.file_size().expect("file metadata") {
            assert_eq!(
                size, expected as u64,
                "file size differs from counted output"
            );
        }
        if let Self::Memory(buffer) = self {
            assert_eq!(
                buffer.lock().unwrap().len(),
                expected,
                "capture size differs from counted output"
            );
        }
    }
    pub fn flush(&self) -> io::Result<()> {
        match self {
            Self::File(file) => file.lock().unwrap().flush(),
            Self::Stdout => io::stdout().flush(),
            Self::Writer(writer) => writer.lock().unwrap().flush(),
            _ => Ok(()),
        }
    }
    fn write_all(&self, bytes: &[u8]) -> io::Result<()> {
        match self {
            Self::Discard => Ok(()),
            Self::Memory(buffer) => {
                buffer.lock().unwrap().extend_from_slice(bytes);
                Ok(())
            }
            Self::File(file) => file.lock().unwrap().write_all(bytes),
            Self::Stdout => io::stdout().write_all(bytes),
            Self::Writer(writer) => writer.lock().unwrap().write_all(bytes),
        }
    }
}

#[derive(Clone, Debug)]
pub struct CountingWriter {
    stats: Arc<MessageStats>,
    output: Output,
}

impl CountingWriter {
    pub fn new(stats: Arc<MessageStats>) -> Self {
        Self::to(stats, Output::Discard)
    }
    pub fn to(stats: Arc<MessageStats>, output: Output) -> Self {
        Self { stats, output }
    }
}

impl Write for CountingWriter {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        if let Err(error) = self.output.write_all(bytes) {
            self.stats
                .sink_errors
                .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            return Err(error);
        }
        self.stats.record_write(bytes);
        Ok(bytes.len())
    }
    fn flush(&mut self) -> io::Result<()> {
        self.output.flush()
    }
}
