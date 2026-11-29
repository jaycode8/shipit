use thiserror::Error;

#[derive(Debug, Error)]
pub enum ShipitError {
    #[error("`git {command}` failed:\n{message}")]
    Git { command: String, message: String },

    #[error("this directory is not a Git repository")]
    NotARepository,

    #[error("{what} is required, and prompting is unavailable")]
    MissingInput { what: String, hint: String },

    #[error("cancelled; the operation was not performed")]
    Cancelled,

    #[error("{reason}")]
    Unsafe { reason: String, hint: String },

    #[error("{reason}")]
    Invalid { reason: String, hint: String },

    #[error("{operation} stopped because of conflicts in:\n{files}")]
    Conflict {
        operation: String,
        files: String,
        hint: String,
    },

    #[error("push rejected: {reason}")]
    Rejected { reason: String, hint: String },
}

impl ShipitError {
    pub fn invalid(reason: impl Into<String>, hint: impl Into<String>) -> Self {
        Self::Invalid {
            reason: reason.into(),
            hint: hint.into(),
        }
    }

    pub fn refused(reason: impl Into<String>, hint: impl Into<String>) -> Self {
        Self::Unsafe {
            reason: reason.into(),
            hint: hint.into(),
        }
    }

    pub fn hint(&self) -> Option<&str> {
        match self {
            Self::NotARepository => Some("Run `shipit init` to set up this directory."),
            Self::MissingInput { hint, .. }
            | Self::Unsafe { hint, .. }
            | Self::Invalid { hint, .. }
            | Self::Conflict { hint, .. }
            | Self::Rejected { hint, .. } => Some(hint),
            Self::Git { .. } | Self::Cancelled => None,
        }
    }

    fn exit_code(&self) -> u8 {
        match self {
            Self::Unsafe { .. } | Self::Cancelled | Self::MissingInput { .. } => 3,
            Self::Conflict { .. } => 4,
            Self::Rejected { .. } => 5,
            _ => 1,
        }
    }
}

pub fn exit_code(failure: &anyhow::Error) -> u8 {
    failure
        .downcast_ref::<ShipitError>()
        .map_or(1, ShipitError::exit_code)
}
