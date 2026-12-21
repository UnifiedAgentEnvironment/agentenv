//! Progress updates emitted by workspace operations.

#[derive(Clone, Copy)]
pub enum Update<'a> {
    Phase(&'a str),
    Task { label: &'a str, message: &'a str },
    TaskFinished { warning: Option<&'a str> },
    Warning(&'a str),
    Detail(&'a str),
    Done(&'a str),
    Finding(&'a crate::Check),
}

impl<'a> Update<'a> {
    pub fn task(label: &'a str, message: &'a str) -> Self {
        Self::Task { label, message }
    }

    pub fn message(self) -> &'a str {
        match self {
            Self::Phase(message)
            | Self::Task { message, .. }
            | Self::Warning(message)
            | Self::Detail(message)
            | Self::Done(message) => message,
            Self::Finding(check) => &check.message,
            Self::TaskFinished { warning } => warning.unwrap_or_default(),
        }
    }
}
