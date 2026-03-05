//! Concrete AWF service implementations.
//!
//! This module contains implementations of various system services that follow the
//! [`Service`](crate::Service) and [`WritableService`](crate::WritableService) traits.

#[cfg(feature = "brightness")]
pub mod brightness;
