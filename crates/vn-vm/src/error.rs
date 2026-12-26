use std::fmt::{self, Write as _};
use std::sync::Arc;

#[derive(Debug, Clone)]
pub struct FrameInfo {
    pub fn_name: Arc<str>,
    pub file: Arc<str>,
    pub line: u32,
}

pub(crate) const TRACE_INNER: usize = 64;
pub(crate) const TRACE_OUTER: usize = 16;
const STACK_LINE_HINT: usize = 96;
const OMITTED_PREFIX: &str = "... ";
const OMITTED_SUFFIX: &str = " calls omitted";

#[derive(Debug, Clone, Default)]
pub struct StackTrace {
    pub inner: Vec<FrameInfo>,
    pub omitted: usize,
    pub outer: Vec<FrameInfo>,
}

pub enum TraceEntry<'a> {
    Frame(&'a FrameInfo),
    Omitted(usize),
}

impl StackTrace {
    pub fn is_empty(&self) -> bool {
        self.inner.is_empty()
    }

    pub fn frames(&self) -> impl Iterator<Item = &FrameInfo> {
        self.inner.iter().chain(&self.outer)
    }

    pub(crate) fn with_calls_at(&self, at: usize, calls: Vec<FrameInfo>) -> Self {
        let mut inner = self.inner.clone();
        let at = at.min(inner.len());
        inner.splice(at..at, calls);
        let mut outer = self.outer.clone();
        let mut omitted = self.omitted;
        let overflow = inner.split_off(inner.len().min(TRACE_INNER));
        if omitted > 0 {
            omitted += overflow.len();
        } else {
            outer.splice(0..0, overflow);
            let dropped = outer.len().saturating_sub(TRACE_OUTER);
            outer.drain(..dropped);
            omitted = dropped;
        }
        Self {
            inner,
            omitted,
            outer,
        }
    }

    pub fn entries(&self) -> impl Iterator<Item = TraceEntry<'_>> {
        let gap = (self.omitted > 0).then_some(TraceEntry::Omitted(self.omitted));
        self.inner
            .iter()
            .map(TraceEntry::Frame)
            .chain(gap)
            .chain(self.outer.iter().map(TraceEntry::Frame))
    }

    pub(crate) fn describe(&self) -> String {
        let mut text = String::with_capacity(self.frames().count() * STACK_LINE_HINT);
        for entry in self.entries() {
            if !text.is_empty() {
                text.push('\n');
            }
            match entry {
                TraceEntry::Frame(frame) => {
                    text.push_str("  at ");
                    text.push_str(&frame.fn_name);
                    text.push_str(" (");
                    vn_core::paths::push_portable_path(&mut text, &frame.file);
                    let _ = write!(text, ":{})", frame.line);
                }
                TraceEntry::Omitted(count) => {
                    text.push_str("  ");
                    text.push_str(&Self::omission_line(count));
                }
            }
        }
        text
    }

    pub(crate) fn held_bytes(&self) -> u64 {
        let calls = self.inner.len() + self.outer.len();
        (calls * (std::mem::size_of::<FrameInfo>() + STACK_LINE_HINT)) as u64
    }

    pub(crate) fn omission_line(count: usize) -> String {
        format!("{OMITTED_PREFIX}{count}{OMITTED_SUFFIX}")
    }

    pub(crate) fn omission_count(line: &str) -> Option<usize> {
        line.strip_prefix(OMITTED_PREFIX)?
            .strip_suffix(OMITTED_SUFFIX)?
            .parse()
            .ok()
    }
}

#[derive(Debug, Clone)]
pub struct RuntimeError {
    pub class: String,
    pub message: String,
    pub trace: Arc<StackTrace>,
    pub cause: Option<Box<RuntimeError>>,

    pub thrown: Option<crate::value::VmValue>,
    pub kind: vn_core::RuntimeErrorKind,
    pub std: Option<Box<vn_types::StdErrorInfo>>,
}

impl RuntimeError {
    pub fn new(message: impl Into<String>) -> Self {
        Self::of_kind(vn_core::RuntimeErrorKind::Error, message)
    }

    pub fn integer_overflow(message: impl Into<String>) -> Self {
        Self::of_kind(vn_core::RuntimeErrorKind::IntegerOverflow, message)
    }

    pub(crate) fn division_by_zero(message: impl Into<String>) -> Self {
        Self::of_kind(vn_core::RuntimeErrorKind::DivisionByZero, message)
    }

    pub(crate) fn range_error(message: impl Into<String>) -> Self {
        Self::of_kind(vn_core::RuntimeErrorKind::RangeError, message)
    }

    pub(crate) fn type_error(message: impl Into<String>) -> Self {
        Self::of_kind(vn_core::RuntimeErrorKind::TypeError, message)
    }

    pub(crate) fn out_of_range(index: i64, len: usize) -> Self {
        Self::of_kind(
            vn_core::RuntimeErrorKind::RangeError,
            format!("index {index} is out of range for length {len}"),
        )
    }

    fn of_kind(kind: vn_core::RuntimeErrorKind, message: impl Into<String>) -> Self {
        Self {
            class: kind.name().to_owned(),
            message: message.into(),
            trace: Arc::default(),
            cause: None,
            thrown: None,
            kind,
            std: None,
        }
    }
}

impl From<vn_types::NativeError> for RuntimeError {
    fn from(e: vn_types::NativeError) -> Self {
        let class = e
            .std
            .as_ref()
            .map_or_else(|| e.kind.name(), |info| info.class.name())
            .to_owned();
        Self {
            class,
            thrown: e.thrown,
            std: e.std,
            ..Self::of_kind(e.kind, e.message)
        }
    }
}

impl From<RuntimeError> for vn_types::NativeError {
    fn from(e: RuntimeError) -> Self {
        vn_types::NativeError {
            std: e.std,
            ..vn_types::NativeError::rethrow(e.kind, e.message, e.thrown)
        }
    }
}

impl fmt::Display for RuntimeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.class, self.message)?;
        for entry in self.trace.entries() {
            match entry {
                TraceEntry::Frame(frame) => write!(
                    f,
                    "\n    at {} ({}:{})",
                    frame.fn_name, frame.file, frame.line
                )?,
                TraceEntry::Omitted(count) => {
                    write!(f, "\n    {}", StackTrace::omission_line(count))?
                }
            }
        }
        Ok(())
    }
}

impl std::error::Error for RuntimeError {}

pub type VmResult<T> = Result<T, RuntimeError>;
pub type VmOutcome = vn_types::Packed<RuntimeError>;
