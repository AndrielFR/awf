//! Iced toolkit adapter for Andriel's Widget Framework.
//!
//! This crate provides integration between `awf` services and the
//! [Iced](https://iced.rs/) GUI framework, allowing any AWF service to
//! integrate seamlessly with the iced runtime.
//!
//! # Example
//!
//! ```rust,ignore
//! fn subscription(&self) -> iced::Subscription<Message> {
//!     awf_iced::subscribe(&self.brightness_service, Message::Brightness)
//! }
//! ```

mod bridge;

pub use bridge::subscribe;
