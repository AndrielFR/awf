use async_watch::{self, Receiver, Sender};
use futures_timer::Delay;
use std::{pin::Pin, sync::Arc, time::Duration};

use futures::{
    Stream,
    future::RemoteHandle,
    task::{Spawn, SpawnError, SpawnExt},
};

use super::device::{BacklightDetector, BacklightDevice};
use crate::{Service, ServiceError, WritableService};

/// Events emitted by the brightness service.
#[derive(Debug, Clone)]
pub enum BrightnessEvent {
    /// Brightness changed. percentage is 0.0..=1.0, raw is the sysfs value.
    Changed { percentage: f64, raw: u64, max: u64 },
    /// No backlight device found on this system.
    Unavailable,
    /// An error occurred reading/writing brightness.
    Error(ServiceError),
}

/// Commands accepted by the brightness service.
#[derive(Debug, Clone)]
pub enum BrightnessCommand {
    /// Set brightness to an absolute percentage (0.0..=1.0).
    Set(f64),
    /// Increase brightness by a percentage delta.
    Increase(f64),
    /// Decrease brightness by a percentage delta.
    Decrease(f64),
}

/// A service that monitors and controls screen brightness via sysfs.
///
/// Internally uses an `async_watch` channel. A background task
/// reads the sysfs brightness file every 150ms and sends updates through
/// the watch channel. Subscribers receive a stream which emits the
/// current brightness immediately upon subscription, followed by
/// any subsequent changes.
pub struct BrightnessService {
    pub(crate) tx: Arc<Sender<BrightnessEvent>>,
    pub(crate) rx: Receiver<BrightnessEvent>,
    pub(crate) device: Option<BacklightDevice>,
}

impl BrightnessService {
    /// Create with auto-detected best backlight device.
    pub async fn new() -> Self {
        Self::with_detector(BacklightDetector::new()).await
    }

    /// Create targeting a specific device by name.
    pub async fn with_device(name: &str) -> Self {
        let detector = BacklightDetector::new();
        let device = detector.detect_by_name(name).await.ok().flatten();

        // Log which device was selected (or none)
        match &device {
            Some(dev) => tracing::info!(
                device = %dev.name,
                max_brightness = dev.max_brightness,
                "brightness service initialized with backlight device"
            ),
            None => tracing::warn!("brightness service initialized with no backlight device"),
        }

        let initial = Self::read_brightness(&device);
        let (tx, rx) = async_watch::channel(initial);

        Self {
            tx: Arc::new(tx),
            rx,
            device,
        }
    }

    /// Create with a custom detector.
    pub async fn with_detector(detector: BacklightDetector) -> Self {
        let device = detector.detect_best().await.ok().flatten();

        // Log which device was selected (or none)
        match &device {
            Some(dev) => tracing::info!(
                device = %dev.name,
                max_brightness = dev.max_brightness,
                "brightness service initialized with backlight device"
            ),
            None => tracing::warn!("brightness service initialized with no backlight device"),
        }

        let initial = Self::read_brightness(&device);
        let (tx, rx) = async_watch::channel(initial);

        Self {
            tx: Arc::new(tx),
            rx,
            device,
        }
    }

    /// Read current brightness.
    fn read_brightness(device: &Option<BacklightDevice>) -> BrightnessEvent {
        match device {
            None => BrightnessEvent::Unavailable,
            Some(dev) => match std::fs::read_to_string(dev.path.join("brightness")) {
                Ok(s) => match s.trim().parse::<u64>() {
                    Ok(raw) => {
                        let percentage = raw as f64 / dev.max_brightness as f64;

                        BrightnessEvent::Changed {
                            percentage,
                            raw,
                            max: dev.max_brightness,
                        }
                    }
                    Err(e) => BrightnessEvent::Error(ServiceError::Io(e.to_string())),
                },
                Err(e) => BrightnessEvent::Error(ServiceError::from(e)),
            },
        }
    }

    /// Returns the maximum brightness value for the detected device.
    ///
    /// Returns `None` if no backlight device was detected.
    pub fn max_brightness(&self) -> Option<u64> {
        self.device.as_ref().map(|d| d.max_brightness)
    }

    /// Returns the current brightness as a raw sysfs value.
    ///
    /// Reads directly from sysfs. Returns `None` if no device is detected,
    /// or if the brightness file cannot be read.
    pub fn actual_brightness(&self) -> Option<u64> {
        let dev = self.device.as_ref()?;

        std::fs::read_to_string(dev.path.join("actual_brightness"))
            .ok()
            .or_else(|| std::fs::read_to_string(dev.path.join("brightness")).ok())
            .and_then(|s| s.trim().parse().ok())
    }

    /// Returns the current brightness as a percentage (0.0..=1.0).
    ///
    /// Convenience method combining `actual_brightness()` and `max_brightness()`.
    pub fn percentage(&self) -> Option<f64> {
        let raw = self.actual_brightness()?;
        let max = self.max_brightness()?;
        if max == 0 {
            return None;
        }

        Some(raw as f64 / max as f64)
    }

    /// Returns a reference to the detected backlight device, if any.
    pub fn device(&self) -> Option<&BacklightDevice> {
        self.device.as_ref()
    }

    /// Start the background polling task and return a future that runs it.
    ///
    /// This method is truly runtime-agnostic as it only returns a future.
    /// The caller is responsible for spawning it onto an executor.
    pub async fn run(&self) {
        Self::run_internal(self.tx.clone(), self.device.clone()).await
    }

    /// Start the background polling task with an owned Arc reference.
    ///
    /// This is useful for spawning the service onto an executor that requires 'static futures.
    pub async fn run_owned(self: Arc<Self>) {
        Self::run_internal(self.tx.clone(), self.device.clone()).await
    }

    /// Internal implementation of the polling loop that takes ownership of its dependencies.
    /// This allows it to be spawned as a 'static future.
    pub(crate) async fn run_internal(
        tx: Arc<Sender<BrightnessEvent>>,
        device: Option<BacklightDevice>,
    ) {
        let interval = if device.is_some() {
            Duration::from_millis(150)
        } else {
            Duration::from_secs(2)
        };

        let mut last_raw: Option<u64> = None;

        loop {
            Delay::new(interval).await;

            let event = match &device {
                None => BrightnessEvent::Unavailable,
                Some(dev) => match async_fs::read_to_string(dev.path.join("brightness")).await {
                    Ok(s) => match s.trim().parse::<u64>() {
                        Ok(raw) => {
                            let percentage = raw as f64 / dev.max_brightness as f64;

                            BrightnessEvent::Changed {
                                percentage,
                                raw,
                                max: dev.max_brightness,
                            }
                        }
                        Err(e) => BrightnessEvent::Error(ServiceError::Io(e.to_string())),
                    },
                    Err(e) => BrightnessEvent::Error(ServiceError::from(e)),
                },
            };

            // Only send if value actually changed
            let should_update = !matches!(
                (&event, last_raw),
                (BrightnessEvent::Changed { raw, .. }, Some(prev)) if *raw == prev
            );

            if should_update {
                // Log the event being emitted
                match &event {
                    BrightnessEvent::Changed {
                        percentage,
                        raw,
                        max,
                    } => {
                        tracing::debug!(
                            percentage = format!("{:.1}%", percentage * 100.0),
                            raw,
                            max,
                            "brightness changed"
                        );
                    }
                    BrightnessEvent::Unavailable => {
                        tracing::debug!("brightness unavailable");
                    }
                    BrightnessEvent::Error(e) => {
                        tracing::warn!(error = %e, "brightness polling error");
                    }
                }

                if let BrightnessEvent::Changed { raw, .. } = &event {
                    last_raw = Some(*raw);
                }

                let _ = tx.send(event);
            }
        }
    }

    /// Spawn the background polling task using the provided spawner.
    ///
    /// Returns a `RemoteHandle` that will cancel the task when dropped.
    pub fn spawn<S: Spawn + ?Sized>(&self, spawner: &S) -> Result<RemoteHandle<()>, SpawnError> {
        spawner.spawn_with_handle(Self::run_internal(self.tx.clone(), self.device.clone()))
    }
}

impl Service for BrightnessService {
    type Event = BrightnessEvent;

    fn subscribe(&self) -> Pin<Box<dyn Stream<Item = Self::Event> + Send>> {
        let rx = self.rx.clone();
        let first_call = true;

        Box::pin(futures::stream::unfold(
            (rx, first_call),
            move |(mut rx, mut first_call)| async move {
                let val = if first_call {
                    rx.borrow().to_owned()
                } else {
                    rx.recv().await.ok()?
                };

                first_call = false;
                Some((val, (rx, first_call)))
            },
        ))
    }
}

impl WritableService for BrightnessService {
    type Command = BrightnessCommand;
    type CommandResult = Result<(), ServiceError>;

    async fn send(&self, command: Self::Command) -> Self::CommandResult {
        tracing::debug!(?command, "brightness command received");

        let device = self.device.as_ref().ok_or(ServiceError::Unavailable)?;
        let current_raw = async_fs::read_to_string(device.path.join("brightness"))
            .await
            .map_err(ServiceError::from)?
            .trim()
            .parse::<u64>()
            .map_err(|e| ServiceError::Io(e.to_string()))?;

        let max = device.max_brightness;
        let current_pct = current_raw as f64 / max as f64;

        let target_pct = match command {
            BrightnessCommand::Set(pct) => pct,
            BrightnessCommand::Increase(delta) => current_pct + delta,
            BrightnessCommand::Decrease(delta) => current_pct - delta,
        };

        // Clamp to valid range
        let target_pct = target_pct.clamp(0.0, 1.0);
        let target_raw = (target_pct * max as f64).round() as u64;

        // Write to sysfs
        async_fs::write(device.path.join("brightness"), target_raw.to_string())
            .await
            .map_err(|e| {
                let err = if e.kind() == std::io::ErrorKind::PermissionDenied {
                    ServiceError::PermissionDenied(format!(
                        "Cannot write to {}. Add user to 'video' group or configure udev rules.",
                        device.path.join("brightness").display()
                    ))
                } else {
                    ServiceError::from(e)
                };

                tracing::warn!(error = %err, "brightness write failed");
                err
            })?;

        tracing::debug!(
            target_pct = format!("{:.1}%", target_pct * 100.0),
            target_raw,
            "brightness set successfully"
        );

        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use std::{fs, path::Path};

    use futures::StreamExt;
    use tempfile::TempDir;

    use super::*;

    /// Helper to create a mock backlight device directory.
    fn create_mock_device(base: &Path, name: &str, max_brightness: u64, brightness: u64) {
        let device_dir = base.join(name);

        fs::create_dir_all(&device_dir).unwrap();
        fs::write(
            device_dir.join("max_brightness"),
            max_brightness.to_string(),
        )
        .unwrap();
        fs::write(device_dir.join("brightness"), brightness.to_string()).unwrap();
    }

    #[compio::test]
    async fn test_subscribe_emits_initial_value() {
        let tmp = TempDir::new().unwrap();
        create_mock_device(tmp.path(), "test_backlight", 1000, 500);

        let detector = BacklightDetector::with_base_path(tmp.path());
        let service = BrightnessService::with_detector(detector).await;

        let mut stream = service.subscribe();
        let first = stream
            .next()
            .await
            .expect("stream should emit initial value");

        match first {
            BrightnessEvent::Changed {
                percentage,
                raw,
                max,
            } => {
                assert_eq!(raw, 500);
                assert_eq!(max, 1000);
                assert!((percentage - 0.5).abs() < f64::EPSILON);
            }
            other => panic!("expected Changed event, got {:?}", other),
        }
    }

    #[compio::test]
    async fn test_subscribe_detects_changes() {
        let tmp = TempDir::new().unwrap();
        create_mock_device(tmp.path(), "test_backlight", 1000, 500);

        let detector = BacklightDetector::with_base_path(tmp.path());
        let service = BrightnessService::with_detector(detector).await;
        let _handle = compio::runtime::spawn(BrightnessService::run_internal(
            service.tx.clone(),
            service.device.clone(),
        ));

        let mut stream = service.subscribe();

        // Consume the initial value
        let _ = stream.next().await;

        // Change brightness externally
        let device_path = tmp.path().join("test_backlight");
        fs::write(device_path.join("brightness"), "750").unwrap();

        // Wait for the polling loop to pick up the change (poll interval is 150ms)
        use futures::future::{Either, select};

        let timeout_result = select(
            Box::pin(stream.next()),
            Box::pin(futures_timer::Delay::new(Duration::from_secs(2))),
        )
        .await;

        let event = match timeout_result {
            Either::Left((value, _)) => value.expect("stream should not end"),
            Either::Right(_) => panic!("should receive update within timeout"),
        };

        match event {
            BrightnessEvent::Changed {
                raw,
                max,
                percentage,
            } => {
                assert_eq!(raw, 750);
                assert_eq!(max, 1000);
                assert!((percentage - 0.75).abs() < f64::EPSILON);
            }
            other => panic!("expected Changed event, got {:?}", other),
        }
    }

    #[compio::test]
    async fn test_unavailable_when_no_device() {
        let tmp = TempDir::new().unwrap();
        // Empty directory — no backlight devices

        let detector = BacklightDetector::with_base_path(tmp.path());
        let service = BrightnessService::with_detector(detector).await;

        let mut stream = service.subscribe();
        let first = stream
            .next()
            .await
            .expect("stream should emit initial value");

        match first {
            BrightnessEvent::Unavailable => { /* expected */ }
            other => panic!("expected Unavailable event, got {:?}", other),
        }
    }

    #[compio::test]
    async fn test_write_brightness() {
        let tmp = TempDir::new().unwrap();
        create_mock_device(tmp.path(), "test_backlight", 1000, 500);

        let detector = BacklightDetector::with_base_path(tmp.path());
        let service = BrightnessService::with_detector(detector).await;

        // Set brightness to 80%
        service.send(BrightnessCommand::Set(0.8)).await.unwrap();

        // Verify the file was written correctly
        let written = fs::read_to_string(tmp.path().join("test_backlight/brightness")).unwrap();
        assert_eq!(written.trim(), "800");
    }

    #[compio::test]
    async fn test_write_brightness_increase() {
        let tmp = TempDir::new().unwrap();
        create_mock_device(tmp.path(), "test_backlight", 1000, 500);

        let detector = BacklightDetector::with_base_path(tmp.path());
        let service = BrightnessService::with_detector(detector).await;

        // Increase brightness by 20% (from 50% to 70%)
        service
            .send(BrightnessCommand::Increase(0.2))
            .await
            .unwrap();

        let written = fs::read_to_string(tmp.path().join("test_backlight/brightness")).unwrap();
        assert_eq!(written.trim(), "700");
    }

    #[compio::test]
    async fn test_write_brightness_decrease() {
        let tmp = TempDir::new().unwrap();
        create_mock_device(tmp.path(), "test_backlight", 1000, 500);

        let detector = BacklightDetector::with_base_path(tmp.path());
        let service = BrightnessService::with_detector(detector).await;

        // Decrease brightness by 20% (from 50% to 30%)
        service
            .send(BrightnessCommand::Decrease(0.2))
            .await
            .unwrap();

        let written = fs::read_to_string(tmp.path().join("test_backlight/brightness")).unwrap();
        assert_eq!(written.trim(), "300");
    }

    #[compio::test]
    async fn test_write_brightness_clamps_to_max() {
        let tmp = TempDir::new().unwrap();
        create_mock_device(tmp.path(), "test_backlight", 1000, 500);

        let detector = BacklightDetector::with_base_path(tmp.path());
        let service = BrightnessService::with_detector(detector).await;

        // Set brightness above 1.0 — should clamp to max
        service.send(BrightnessCommand::Set(1.5)).await.unwrap();

        let written = fs::read_to_string(tmp.path().join("test_backlight/brightness")).unwrap();
        assert_eq!(written.trim(), "1000");
    }

    #[compio::test]
    async fn test_write_brightness_clamps_to_zero() {
        let tmp = TempDir::new().unwrap();
        create_mock_device(tmp.path(), "test_backlight", 1000, 500);

        let detector = BacklightDetector::with_base_path(tmp.path());
        let service = BrightnessService::with_detector(detector).await;

        // Decrease by more than current — should clamp to 0
        service
            .send(BrightnessCommand::Decrease(0.8))
            .await
            .unwrap();

        let written = fs::read_to_string(tmp.path().join("test_backlight/brightness")).unwrap();
        assert_eq!(written.trim(), "0");
    }

    #[compio::test]
    async fn test_write_unavailable_returns_error() {
        let tmp = TempDir::new().unwrap();
        // No devices

        let detector = BacklightDetector::with_base_path(tmp.path());
        let service = BrightnessService::with_detector(detector).await;

        let result = service.send(BrightnessCommand::Set(0.5)).await;
        assert!(result.is_err());
        match result.unwrap_err() {
            ServiceError::Unavailable => { /* expected */ }
            other => panic!("expected Unavailable error, got {:?}", other),
        }
    }

    #[compio::test]
    async fn test_multiple_subscribers() {
        let tmp = TempDir::new().unwrap();
        create_mock_device(tmp.path(), "test_backlight", 1000, 500);

        let detector = BacklightDetector::with_base_path(tmp.path());
        let service = BrightnessService::with_detector(detector).await;

        // Two independent subscribers
        let mut stream1 = service.subscribe();
        let mut stream2 = service.subscribe();

        // Both should emit the same initial value
        let event1 = stream1.next().await.expect("stream1 should emit");
        let event2 = stream2.next().await.expect("stream2 should emit");

        match (&event1, &event2) {
            (
                BrightnessEvent::Changed { raw: r1, .. },
                BrightnessEvent::Changed { raw: r2, .. },
            ) => {
                assert_eq!(*r1, 500);
                assert_eq!(*r2, 500);
            }
            _ => panic!(
                "both streams should emit Changed, got {:?} and {:?}",
                event1, event2
            ),
        }
    }

    #[compio::test]
    async fn test_max_brightness() {
        let tmp = TempDir::new().unwrap();
        create_mock_device(tmp.path(), "test_backlight", 1000, 500);

        let detector = BacklightDetector::with_base_path(tmp.path());
        let service = BrightnessService::with_detector(detector).await;

        assert_eq!(service.max_brightness(), Some(1000));
    }

    #[compio::test]
    async fn test_max_brightness_no_device() {
        let tmp = TempDir::new().unwrap();

        let detector = BacklightDetector::with_base_path(tmp.path());
        let service = BrightnessService::with_detector(detector).await;

        assert_eq!(service.max_brightness(), None);
    }

    #[compio::test]
    async fn test_actual_brightness() {
        let tmp = TempDir::new().unwrap();
        create_mock_device(tmp.path(), "test_backlight", 1000, 750);

        let detector = BacklightDetector::with_base_path(tmp.path());
        let service = BrightnessService::with_detector(detector).await;

        assert_eq!(service.actual_brightness(), Some(750));
    }

    #[compio::test]
    async fn test_percentage() {
        let tmp = TempDir::new().unwrap();
        create_mock_device(tmp.path(), "test_backlight", 1000, 750);

        let detector = BacklightDetector::with_base_path(tmp.path());
        let service = BrightnessService::with_detector(detector).await;
        let pct = service.percentage().unwrap();

        assert!((pct - 0.75).abs() < f64::EPSILON);
    }

    #[compio::test]
    async fn test_device_accessor() {
        let tmp = TempDir::new().unwrap();
        create_mock_device(tmp.path(), "test_backlight", 1000, 500);

        let detector = BacklightDetector::with_base_path(tmp.path());
        let service = BrightnessService::with_detector(detector).await;
        let dev = service.device().unwrap();

        assert_eq!(dev.name, "test_backlight");
    }
}
