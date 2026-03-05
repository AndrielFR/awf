//! Brightness control service implementation.
//!
//! This module provides the [`BrightnessService`] for monitoring and controlling
//! system backlight brightness. It includes support for auto-detecting backlight
//! devices via [`BacklightDetector`].

mod device;
mod service;

pub use device::{BacklightDetector, BacklightDevice};
pub use service::{BrightnessCommand, BrightnessEvent, BrightnessService};
