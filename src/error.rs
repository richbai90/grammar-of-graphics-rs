use std::fmt;

use arrow_schema::ArrowError;

/// Crate-wide error type, mapped to typed Python exceptions in `python`.
#[derive(Debug, thiserror::Error)]
pub enum GogError {
    /// Invalid or missing data (bad column type, ragged columns, ...).
    #[error("data error: {0}")]
    Data(String),
    /// A required aesthetic or variable is missing for the geom/stat.
    #[error("plot specification error: {0}")]
    Spec(String),
    /// A variable named in a mapping does not exist in the data.
    #[error("unknown variable {0:?}")]
    UnknownVariable(String),
    /// Scale/coord configuration problem.
    #[error("scale error: {0}")]
    Scale(String),
    /// Rendering failure.
    #[error("render error: {0}")]
    Render(String),
}

pub type GogResult<T> = Result<T, GogError>;

impl From<ArrowError> for GogError {
    fn from(e: ArrowError) -> Self {
        GogError::Data(format!("arrow error: {e}"))
    }
}

impl GogError {
    pub fn data(msg: impl fmt::Display) -> Self {
        GogError::Data(msg.to_string())
    }
}
