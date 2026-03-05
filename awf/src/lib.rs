//! Core library for Andriel's Widget Framework.
//!
//! This crate provides [`Service`] and [`WritableService`] traits that form the
//! foundation of the AWF ecosystem. It also includes concrete service implementations
//! in the [`services`] module.

mod error;
mod service;
pub mod services;

pub use error::ServiceError;
pub use service::{Service, WritableService};