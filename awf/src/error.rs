//! Error types for Andriel's Widget Framework.
//!
//! This module defines the [`ServiceError`] enum, which is the unified error
//! type used across all AWF service implementations and adapters.

/// Shared error type for all services.
/// Must be Clone because events containing errors are propagated through watch channels.
#[derive(Debug, Clone, thiserror::Error)]
pub enum ServiceError {
    /// An I/O error occurred. Uses String because std::io::Error is not Clone.
    #[error("io error: {0}")]
    Io(String),
    /// The service or device is unavailable.
    #[error("device unavailable")]
    Unavailable,
    /// The requested device was not found.
    #[error("device not found")]
    DeviceNotFound,
    /// Permission denied when accessing a resource.
    #[error("permission denied: {0}")]
    PermissionDenied(String),
}

impl From<std::io::Error> for ServiceError {
    fn from(e: std::io::Error) -> Self {
        ServiceError::Io(e.to_string())
    }
}
