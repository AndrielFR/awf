//! Bridge module for integrating `awf` services with Iced.
//!
//! This module provides the [`subscribe`] function that converts an
//! [`awf::Service`] into an [`iced::Subscription`], allowing
//! services to emit messages that update the UI.

use std::{
    any::TypeId,
    hash::{Hash, Hasher},
    sync::Mutex,
};

use awf::Service;
use futures::StreamExt;
use iced::Subscription;

/// Convert any [`awf:Service`] into an [`iced::Subscription`].
///
/// This function bridges the service layer with Iced `Subscription` system.
/// It spawns a background task that forwards service events as messages
/// to the app.
///
/// The subscription uses a stable identity based on the service's
/// [`TypeId`], preventing iced from recreating it every frame.
///
/// # Arguments
/// * `service` - A reference to any type implementing [`awf::Service`]
/// * `f` - A function mapping service events to iced messages
///
/// # Example
/// ```rust,ignore
/// fn subscription(&self) -> iced::Subscription<Message> {
///     awf_iced::subscribe(&self.brightness_service, Message::Brightness)
/// }
/// ```
pub fn subscribe<S, M>(service: &S, f: impl Fn(S::Event) -> M + Send + 'static) -> Subscription<M>
where
    S: Service,
    M: Send + 'static,
{
    let stream = service.subscribe();
    let mapped = stream.map(f);

    let data = SubscribeData {
        id: TypeId::of::<S>(),
        stream: Mutex::new(Some(mapped)),
    };

    Subscription::run_with(data, |wrapper| {
        wrapper
            .stream
            .lock()
            .expect("Mutex poisoned")
            .take()
            .expect("Iced attempted to start the stream but it was already consumed")
    })
}

/// A wrapper to smuggle an eagerly instantiated stream into iced's `run_with`.
pub struct SubscribeData<T> {
    id: TypeId,
    // We use a Mutex so we can `take()` the stream from the shared reference `&D`
    // when iced evaluates the function pointer builder.
    stream: Mutex<Option<T>>,
}

// Only hash the `TypeId` so the subscription identity remains stable
// across different frames, preventing iced from recreating it.
impl<T> Hash for SubscribeData<T> {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.id.hash(state);
    }
}

impl<T> Eq for SubscribeData<T> {}

impl<T> PartialEq for SubscribeData<T> {
    fn eq(&self, other: &Self) -> bool {
        self.id == other.id
    }
}
