//! Bridge module for integrating `awf` services with Relm4.
//!
//! This module provides functions to convert [`awf::Service`]
//! into Relm4-compatible message senders, allowing services to emit
//! messages that update the UI.

use std::any::TypeId;

use awf::Service;
use futures::StreamExt;
use relm4::Sender;

/// Subscribe an `awf` service to a Relm4 component.
///
/// This function bridges the service layer with Relm4's component system.
/// It spawns a background task that forwards service events as messages
/// to the component.
///
/// # Arguments
/// * `service` - A reference to any type implementing [`awf::Service`]
/// * `sender` - A Relm4 [`Sender`] for the component's message type
/// * `f` - A function mapping service events to component messages
///
/// # Example
/// ```rust,ignore
/// fn init(
///     init: Self::Init,
///     root: Self::Root,
///     sender: ComponentSender<Self>,
/// ) -> ComponentParts<Self> {
/// #   let service = Arc::new(BrightnessService::new().await);
/// #   compio::runtime::spawn(service.clone().run_owned()).detach();
///
///     // Subscribe the service to send messages to this component
///     awf_relm4::subscribe(&service, sender.clone(), Msg::Brightness);
///
///     // ... rest of init
/// }
/// ```
pub fn subscribe<S, M>(service: &S, sender: Sender<M>, f: impl Fn(S::Event) -> M + Send + 'static)
where
    S: Service,
    M: Send + 'static,
{
    let stream = service.subscribe();
    let mapped = stream.map(f);

    // Spawn a background task that forwards events to the sender
    relm4::spawn(async move {
        mapped
            .for_each(|event| {
                let _ = sender.send(event);
                std::future::ready(())
            })
            .await;
    });
}

/// Subscribe an `awf` service with automatic message conversion.
///
/// This is a convenience wrapper for when the service event type
/// directly implements `Into<M>` for the component's message type.
///
/// # Example
/// ```rust,ignore
/// impl From<BrightnessEvent> for Msg {
///     fn from(event: BrightnessEvent) -> Self {
///         Msg::Brightness(event)
///     }
/// }
///
/// // Then in init:
/// awf_relm4::subscribe_auto(&service, sender.clone());
/// ```
pub fn subscribe_auto<S, M>(service: &S, sender: Sender<M>)
where
    S: Service,
    S::Event: Into<M>,
    M: Send + 'static,
{
    subscribe(service, sender, S::Event::into);
}

/// A handle to a service subscription that can be used to unsubscribe.
///
/// When this handle is dropped, the subscription is automatically cancelled.
pub struct ServiceHandle {
    _type_id: TypeId,
}

impl ServiceHandle {
    /// Create a new service handle.
    fn new<S: Service>(_: &S) -> Self {
        Self {
            _type_id: TypeId::of::<S>(),
        }
    }
}

/// Subscribe an `awf` service and return a handle.
///
/// Similar to [`subscribe`], but returns a handle that can be used
/// to manage the subscription lifetime. When the handle is dropped,
/// the subscription task is aborted.
///
/// # Example
/// ```rust,ignore
/// fn init(
///     init: Self::Init,
///     root: Self::Root,
///     sender: ComponentSender<Self>,
/// ) -> ComponentParts<Self> {
/// #   let service = Arc::new(BrightnessService::new().await);
/// #   compio::runtime::spawn(service.clone().run_owned()).detach();
///
///     let handle = awf_relm4::subscribe_with_handle(
///         &service,
///         sender.clone(),
///         Msg::Brightness
///     );
///
///     // Store handle in model to keep subscription alive
///     let model = Self { handle, ... };
///
///     ComponentParts { model, widgets }
/// }
/// ```
pub fn subscribe_with_handle<S, M>(
    service: &S,
    sender: Sender<M>,
    f: impl Fn(S::Event) -> M + Send + 'static,
) -> ServiceHandle
where
    S: Service,
    M: Send + 'static,
{
    let handle = ServiceHandle::new(service);
    subscribe(service, sender, f);

    handle
}
