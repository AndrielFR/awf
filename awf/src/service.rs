use futures::Stream;
use std::pin::Pin;

/// A background service that exposes reactive state via streams.
///
/// Services produce a stream of events that toolkit adapters can convert
/// into toolkit-native subscription types (e.g., iced::Subscription).
///
/// # Stability
/// This trait is 0.1-unstable. It will be validated against multiple
/// service implementations before stabilization.
///
/// # Contract
/// - `subscribe()` MUST emit the current state immediately (cold-start semantics)
/// - Multiple calls to `subscribe()` MUST return independent streams
/// - Streams should stay open even on errors (emit error events, don't terminate)
pub trait Service: Send + Sync + 'static {
    /// The event type this service produces.
    /// Must include error/unavailable variants for graceful degradation.
    type Event: Send + Clone + 'static;

    /// Subscribe to this service's event stream.
    ///
    /// Returns a stream that immediately emits the current state,
    /// then emits updates as they occur. Each call produces an
    /// independent stream.
    fn subscribe(&self) -> Pin<Box<dyn Stream<Item = Self::Event> + Send>>;
}

/// A service that also accepts commands to change state.
///
/// Extends `Service` with the ability to send commands (e.g., set brightness).
/// Commands are processed asynchronously and may fail.
pub trait WritableService: Service {
    /// The command type this service accepts.
    type Command: Send + 'static;

    /// The result of executing a command.
    type CommandResult: Send + 'static;

    /// Send a command to the service.
    ///
    /// This is an async operation that returns when the command has been processed.
    /// The service's event stream will reflect any state changes caused by the command.
    fn send(&self, command: Self::Command) -> impl Future<Output = Self::CommandResult> + Send;
}
