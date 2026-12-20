//! Progress updates emitted by workspace operations.

#[derive(Clone, Copy)]
pub enum Update<'a> {
    Phase(&'a str),
    Task { label: &'a str, message: &'a str },
    Detail(&'a str),
}

impl<'a> Update<'a> {
    pub fn task(label: &'a str, message: &'a str) -> Self {
        Self::Task { label, message }
    }

    pub fn message(self) -> &'a str {
        match self {
            Self::Phase(message) | Self::Task { message, .. } | Self::Detail(message) => message,
        }
    }
}
