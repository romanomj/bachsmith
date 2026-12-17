//! Cross-platform display & system idle-sleep prevention while Bachsmith is running.
//!
//! USB MIDI drum strikes do not count as keyboard/mouse user activity on macOS or Windows,
//! which otherwise causes laptops and TVs to dim or lock mid-song. [`KeepAwakeGuard`] holds
//! a native OS display-awake assertion for the lifetime of the app and releases it cleanly
//! on exit (or crash).

/// RAII guard keeping the display and system awake while Bachsmith is running.
pub struct KeepAwakeGuard {
    #[cfg(target_os = "macos")]
    child: Option<std::process::Child>,
    #[cfg(target_os = "windows")]
    active: bool,
}

impl KeepAwakeGuard {
    /// Acquire a platform-native display & idle-sleep inhibitor.
    ///
    /// Never fails fatally — if the OS denies or lacks the mechanism, logs a warning and
    /// returns an inactive guard so gameplay continues uninterrupted.
    pub fn acquire() -> Self {
        #[cfg(target_os = "macos")]
        {
            Self::acquire_macos()
        }
        #[cfg(target_os = "windows")]
        {
            Self::acquire_windows()
        }
        #[cfg(not(any(target_os = "macos", target_os = "windows")))]
        {
            Self {}
        }
    }

    /// Returns `true` if a native OS display-awake assertion is actively held.
    #[allow(dead_code)]
    pub fn is_active(&self) -> bool {
        #[cfg(target_os = "macos")]
        {
            self.child.is_some()
        }
        #[cfg(target_os = "windows")]
        {
            self.active
        }
        #[cfg(not(any(target_os = "macos", target_os = "windows")))]
        {
            false
        }
    }

    #[cfg(target_os = "macos")]
    fn acquire_macos() -> Self {
        use std::process::{Command, Stdio};

        let pid = std::process::id().to_string();
        // `-d` prevents display sleep, `-i` prevents system idle sleep, and `-w <pid>`
        // automatically terminates caffeinate when Bachsmith exits (even on crash/SIGKILL).
        match Command::new("/usr/bin/caffeinate")
            .args(["-d", "-i", "-w", &pid])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
        {
            Ok(child) => {
                eprintln!(
                    "bachsmith-render: display sleep inhibitor active (macOS caffeinate -d -i -w {pid})"
                );
                Self { child: Some(child) }
            }
            Err(err) => {
                eprintln!("bachsmith-render: could not start macOS caffeinate ({err})");
                Self { child: None }
            }
        }
    }

    #[cfg(target_os = "windows")]
    fn acquire_windows() -> Self {
        const ES_CONTINUOUS: u32 = 0x8000_0000;
        const ES_SYSTEM_REQUIRED: u32 = 0x0000_0001;
        const ES_DISPLAY_REQUIRED: u32 = 0x0000_0002;

        // SAFETY: `SetThreadExecutionState` is a standard thread-safe Win32 kernel32 API taking
        // a bitmask value and returning the previous execution state (`0` on failure).
        let prev = unsafe {
            SetThreadExecutionState(ES_CONTINUOUS | ES_SYSTEM_REQUIRED | ES_DISPLAY_REQUIRED)
        };
        if prev != 0 {
            eprintln!("bachsmith-render: display sleep inhibitor active (Windows display+system awake)");
            Self { active: true }
        } else {
            eprintln!("bachsmith-render: SetThreadExecutionState returned 0 (sleep inhibitor inactive)");
            Self { active: false }
        }
    }
}

impl Drop for KeepAwakeGuard {
    fn drop(&mut self) {
        #[cfg(target_os = "macos")]
        {
            if let Some(mut child) = self.child.take() {
                let _ = child.kill();
                let _ = child.wait();
            }
        }
        #[cfg(target_os = "windows")]
        {
            if self.active {
                const ES_CONTINUOUS: u32 = 0x8000_0000;
                // SAFETY: Clearing `ES_DISPLAY_REQUIRED | ES_SYSTEM_REQUIRED` restores normal
                // OS display/system sleep behavior when Bachsmith exits.
                unsafe {
                    SetThreadExecutionState(ES_CONTINUOUS);
                }
                self.active = false;
            }
        }
    }
}

#[cfg(target_os = "windows")]
#[link(name = "kernel32")]
extern "system" {
    fn SetThreadExecutionState(es_flags: u32) -> u32;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keep_awake_guard_acquires_and_drops_cleanly() {
        let guard = KeepAwakeGuard::acquire();
        #[cfg(any(target_os = "windows", target_os = "macos"))]
        assert!(guard.is_active());
        drop(guard);
    }
}
