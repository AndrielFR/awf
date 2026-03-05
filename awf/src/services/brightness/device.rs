use std::path::PathBuf;

use futures::StreamExt;

use crate::ServiceError;

/// Default sysfs path where backlight devices are exposed by the kernel.
const DEFAULT_BACKLIGHT_PATH: &str = "/sys/class/backlight";

/// Represents a discovered backlight device.
///
/// Each backlight device corresponds to a directory under `/sys/class/backlight/`
/// and exposes brightness controls through sysfs files.
#[derive(Debug, Clone)]
pub struct BacklightDevice {
    /// Device name (e.g., "amdgpu_bl1").
    pub name: String,
    /// Full path to the device directory in sysfs.
    pub path: PathBuf,
    /// Maximum brightness value supported by this device.
    pub max_brightness: u64,
}

/// Scans sysfs for backlight devices.
///
/// Supports custom base paths for testing without real sysfs access.
/// The detector reads `/sys/class/backlight/` (or a custom path) and
/// discovers all valid backlight devices by reading their `max_brightness` files.
pub struct BacklightDetector {
    /// Base path to scan for backlight device directories.
    base_path: PathBuf,
}

impl BacklightDetector {
    /// Creates a new detector that scans the default sysfs backlight path.
    pub fn new() -> Self {
        Self {
            base_path: PathBuf::from(DEFAULT_BACKLIGHT_PATH),
        }
    }

    /// Creates a new detector with a custom base path.
    ///
    /// This is the primary testability escape hatch — tests can point
    /// the detector at a temporary directory populated with mock sysfs entries.
    pub fn with_base_path(path: impl Into<PathBuf>) -> Self {
        Self {
            base_path: path.into(),
        }
    }

    /// Discovers all valid backlight devices under the base path.
    ///
    /// Iterates over directory entries in the base path, reading each entry's
    /// `max_brightness` file to determine device capabilities. Entries that
    /// cannot be read, parsed, or have a `max_brightness` of zero are skipped
    /// with a warning log.
    ///
    /// Returns devices sorted by `max_brightness` descending (best device first).
    ///
    /// # Errors
    ///
    /// Returns `Err` only for truly unexpected I/O failures during directory
    /// iteration. A missing base path is not an error — it returns `Ok(vec![])`.
    pub async fn detect(&self) -> Result<Vec<BacklightDevice>, ServiceError> {
        // Attempt to open the base directory. If it doesn't exist, that's fine —
        // the system simply has no backlight devices exposed via sysfs.
        let mut dir = match async_fs::read_dir(&self.base_path).await {
            Ok(dir) => dir,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                return Ok(vec![]);
            }
            Err(e) => {
                return Err(ServiceError::from(e));
            }
        };

        let mut devices = Vec::new();

        // Iterate over each entry in the backlight directory.
        while let Some(entry_result) = dir.next().await {
            let entry = entry_result?;
            let entry_path = entry.path();
            let name = match entry.file_name().into_string() {
                Ok(name) => name,
                Err(os_str) => {
                    tracing::warn!(
                        path = %entry_path.display(),
                        "skipping backlight entry with non-UTF-8 name: {:?}",
                        os_str,
                    );
                    continue;
                }
            };

            // Read the max_brightness file for this device.
            let max_brightness_path = entry_path.join("max_brightness");
            let content = match async_fs::read_to_string(&max_brightness_path).await {
                Ok(content) => content,
                Err(e) => {
                    tracing::warn!(
                        device = %name,
                        path = %max_brightness_path.display(),
                        error = %e,
                        "skipping backlight device: failed to read max_brightness",
                    );
                    continue;
                }
            };

            // Parse the max_brightness value.
            let max_brightness = match content.trim().parse::<u64>() {
                Ok(val) => val,
                Err(e) => {
                    tracing::warn!(
                        device = %name,
                        content = %content.trim(),
                        error = %e,
                        "skipping backlight device: failed to parse max_brightness",
                    );
                    continue;
                }
            };

            // Skip devices with zero max_brightness — they're not usable.
            if max_brightness == 0 {
                tracing::warn!(
                    device = %name,
                    "skipping backlight device: max_brightness is 0",
                );
                continue;
            }

            devices.push(BacklightDevice {
                name,
                path: entry_path,
                max_brightness,
            });
        }

        // Sort by max_brightness descending so the best device is first.
        devices.sort_by_key(|d| std::cmp::Reverse(d.max_brightness));

        tracing::debug!(
            count = devices.len(),
            "backlight device scan complete"
        );

        Ok(devices)
    }

    /// Detects the best available backlight device.
    ///
    /// Returns the device with the highest `max_brightness`, or `None` if
    /// no valid backlight devices are found.
    pub async fn detect_best(&self) -> Result<Option<BacklightDevice>, ServiceError> {
        let devices = self.detect().await?;
        let result = devices.into_iter().next();

        match &result {
            Some(dev) => tracing::debug!(
                device = %dev.name,
                max_brightness = dev.max_brightness,
                "selected best backlight device"
            ),
            None => tracing::debug!("no backlight devices found"),
        }

        Ok(result)
    }

    /// Detects a specific backlight device by name.
    ///
    /// Scans all devices and returns the one matching the given name,
    /// or `None` if no device with that name exists.
    pub async fn detect_by_name(
        &self,
        name: &str,
    ) -> Result<Option<BacklightDevice>, ServiceError> {
        let devices = self.detect().await?;
        Ok(devices.into_iter().find(|d| d.name == name))
    }
}

impl Default for BacklightDetector {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use tempfile::TempDir;

    use super::*;

    /// Helper to create a mock backlight device directory with max_brightness and brightness files.
    fn create_mock_device(
        base: &std::path::Path,
        name: &str,
        max_brightness: u64,
        brightness: u64,
    ) {
        let device_dir = base.join(name);
        fs::create_dir_all(&device_dir).unwrap();
        fs::write(
            device_dir.join("max_brightness"),
            max_brightness.to_string(),
        )
        .unwrap();
        fs::write(device_dir.join("brightness"), brightness.to_string()).unwrap();
    }

    #[test]
    fn test_detect_no_devices() {
        futures::executor::block_on(async {
            let tmp = TempDir::new().unwrap();
            let detector = BacklightDetector::with_base_path(tmp.path());
            let devices = detector.detect().await.unwrap();

            assert!(devices.is_empty(), "empty dir should return empty vec");
        })
    }

    #[test]
    fn test_detect_single_device() {
        futures::executor::block_on(async {
            let tmp = TempDir::new().unwrap();
            create_mock_device(tmp.path(), "amdgpu_bl1", 1000, 500);

            let detector = BacklightDetector::with_base_path(tmp.path());
            let devices = detector.detect().await.unwrap();

            assert_eq!(devices.len(), 1);
            assert_eq!(devices[0].name, "amdgpu_bl1");
            assert_eq!(devices[0].max_brightness, 1000);
        })
    }

    #[test]
    fn test_detect_multiple_selects_highest() {
        futures::executor::block_on(async {
            let tmp = TempDir::new().unwrap();
            create_mock_device(tmp.path(), "amdgpu_bl1", 1000, 500);
            create_mock_device(tmp.path(), "acpi_video0", 100, 50);

            let detector = BacklightDetector::with_base_path(tmp.path());
            let devices = detector.detect().await.unwrap();

            assert_eq!(devices.len(), 2);
            // Sorted by max_brightness descending — amdgpu_bl1 (1000) first
            assert_eq!(devices[0].name, "amdgpu_bl1");
            assert_eq!(devices[0].max_brightness, 1000);
            assert_eq!(devices[1].name, "acpi_video0");
            assert_eq!(devices[1].max_brightness, 100);
        })
    }

    #[test]
    fn test_detect_skips_zero_max() {
        futures::executor::block_on(async {
            let tmp = TempDir::new().unwrap();
            create_mock_device(tmp.path(), "broken_device", 0, 0);
            create_mock_device(tmp.path(), "good_device", 500, 250);

            let detector = BacklightDetector::with_base_path(tmp.path());
            let devices = detector.detect().await.unwrap();
            assert_eq!(
                devices.len(),
                1,
                "device with max_brightness=0 should be excluded"
            );
            assert_eq!(devices[0].name, "good_device");
        })
    }

    #[test]
    fn test_detect_best() {
        futures::executor::block_on(async {
            let tmp = TempDir::new().unwrap();
            create_mock_device(tmp.path(), "amdgpu_bl1", 1000, 500);
            create_mock_device(tmp.path(), "acpi_video0", 100, 50);

            let detector = BacklightDetector::with_base_path(tmp.path());
            let best = detector.detect_best().await.unwrap();

            assert!(best.is_some());
            assert_eq!(best.unwrap().name, "amdgpu_bl1");
        })
    }

    #[test]
    fn test_detect_best_empty() {
        futures::executor::block_on(async {
            let tmp = TempDir::new().unwrap();
            let detector = BacklightDetector::with_base_path(tmp.path());
            let best = detector.detect_best().await.unwrap();
            assert!(best.is_none(), "no devices should return None");
        })
    }

    #[test]
    fn test_nonexistent_base_path() {
        futures::executor::block_on(async {
            let detector = BacklightDetector::with_base_path("/tmp/awf_nonexistent_path_12345");
            let devices = detector.detect().await.unwrap();
            assert!(
                devices.is_empty(),
                "nonexistent path should return empty vec, not error"
            );
        })
    }

    #[test]
    fn test_detect_by_name() {
        futures::executor::block_on(async {
            let tmp = TempDir::new().unwrap();
            create_mock_device(tmp.path(), "amdgpu_bl1", 1000, 500);
            create_mock_device(tmp.path(), "acpi_video0", 100, 50);

            let detector = BacklightDetector::with_base_path(tmp.path());
            let found = detector.detect_by_name("acpi_video0").await.unwrap();
            assert!(found.is_some());
            assert_eq!(found.unwrap().name, "acpi_video0");

            let not_found = detector.detect_by_name("nonexistent").await.unwrap();
            assert!(not_found.is_none());
        })
    }
}
