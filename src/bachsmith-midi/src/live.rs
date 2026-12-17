//! Live Windows WinMM USB MIDI input source using `midir` + lock-free `rtrb` SPSC ring buffer.

use crate::types::{
    DriverModeHint, MidiConnectionState, MidiError, MidiInputSource, RawMidiEvent,
};
use midir::{Ignore, MidiInput, MidiInputConnection};
use rtrb::{Consumer, RingBuffer};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// Fixed lock-free SPSC ring buffer capacity (~32 KB contiguous, >4x burst headroom).
pub const RING_BUFFER_CAPACITY: usize = 1024;

/// Default periodic port health / hot-plug poll cadence (~1 Hz).
pub const DEFAULT_PORT_POLL_INTERVAL: Duration = Duration::from_secs(1);

/// Mandatory Windows USB PnP settle delay after dropping a WinMM handle before reopening.
pub const PNP_SETTLE_DELAY: Duration = Duration::from_millis(300);

/// Enumerate currently available OS MIDI input port names via `midir`.
pub fn list_input_ports() -> Result<Vec<String>, MidiError> {
    let midi_in =
        MidiInput::new("bachsmith-midi-enum").map_err(|e| MidiError::BackendInit(e.to_string()))?;
    let ports = midi_in.ports();
    let mut names = Vec::with_capacity(ports.len());
    for port in &ports {
        match midi_in.port_name(port) {
            Ok(name) => names.push(name),
            Err(e) => names.push(format!("<unavailable port: {e}>")),
        }
    }
    Ok(names)
}

/// Returns `true` if `port_name` matches a Roland TD-07 MIDI endpoint (case-insensitive).
pub fn is_td07_port(port_name: &str) -> bool {
    contains_ascii_case_insensitive(port_name, "TD-07")
}

/// Choose the best MIDI input port index using Bachsmith's zero-setup priority:
/// 1. Exact match against `exact_preferred` (if set, e.g., from `calibration.json`).
/// 2. First port matching any substring in `patterns` (case-insensitive, respecting pattern priority).
pub fn select_preferred_port(
    port_names: &[String],
    exact_preferred: Option<&str>,
    patterns: &[String],
) -> Option<usize> {
    if let Some(exact) = exact_preferred {
        if !exact.is_empty() {
            if let Some(idx) = port_names.iter().position(|name| name == exact) {
                return Some(idx);
            }
        }
    }
    for pattern in patterns {
        if pattern.is_empty() {
            continue;
        }
        if let Some(idx) = port_names
            .iter()
            .position(|name| contains_ascii_case_insensitive(name, pattern))
        {
            return Some(idx);
        }
    }
    None
}

/// Choose the best live MIDI input port index, extending [`select_preferred_port`] with a
/// zero-setup fallback for non-Roland / macOS CoreMIDI USB-MIDI adapters when in Auto mode
/// (`exact_preferred == None`): picks the first non-virtual hardware port available.
pub fn select_live_port(
    port_names: &[String],
    exact_preferred: Option<&str>,
    patterns: &[String],
) -> Option<usize> {
    if let Some(idx) = select_preferred_port(port_names, exact_preferred, patterns) {
        return Some(idx);
    }
    // If the user explicitly pinned a port name, wait for that exact device rather than hijacking another.
    if exact_preferred.is_some_and(|s| !s.trim().is_empty()) {
        return None;
    }
    // Auto mode fallback: connect to the first real (non-virtual) hardware MIDI port
    // (e.g. generic USB-C MIDI interface, Alesis, Yamaha, or TD-07 in GENERIC mode on macOS).
    port_names.iter().position(|name| {
        let trimmed = name.trim();
        !trimmed.is_empty() && !is_virtual_system_port(trimmed)
    })
}

fn is_virtual_system_port(name: &str) -> bool {
    contains_ascii_case_insensitive(name, "iac driver")
        || contains_ascii_case_insensitive(name, "network session")
        || contains_ascii_case_insensitive(name, "microsoft gs")
        || contains_ascii_case_insensitive(name, "midi through")
}

fn contains_ascii_case_insensitive(haystack: &str, needle: &str) -> bool {
    let n = needle.as_bytes();
    if n.is_empty() {
        return true;
    }
    haystack
        .as_bytes()
        .windows(n.len())
        .any(|window| window.eq_ignore_ascii_case(n))
}

/// Live WinMM USB MIDI input source with QPC callback stamping, lock-free `rtrb` SPSC
/// transport, zero-setup `"TD-07"` auto-detect, and deterministic hot-plug teardown.
pub struct WinMmMidiSource {
    preferred_port_name: Option<String>,
    preferred_patterns: Vec<String>,
    session_origin: Instant,
    connection: Option<MidiInputConnection<()>>,
    consumer: Option<Consumer<RawMidiEvent>>,
    dropped_queue_full: Arc<AtomicU64>,
    state: MidiConnectionState,
    connected_port_name: Option<String>,
    last_poll: Option<Instant>,
    poll_interval: Duration,
    reconnect_requested: bool,
    reconnect_not_before: Option<Instant>,
    has_td07_wasapi_audio: bool,
}

impl WinMmMidiSource {
    /// Create a live WinMM MIDI source and attempt an immediate non-failing connect.
    ///
    /// If no matching kit is attached yet, this succeeds calmly in
    /// [`MidiConnectionState::Disconnected`] and auto-connects once USB appears.
    pub fn new(preferred_port_name: Option<String>, preferred_patterns: Vec<String>) -> Self {
        let mut source = Self {
            preferred_port_name,
            preferred_patterns,
            session_origin: Instant::now(),
            connection: None,
            consumer: None,
            dropped_queue_full: Arc::new(AtomicU64::new(0)),
            state: MidiConnectionState::Disconnected,
            connected_port_name: None,
            last_poll: None,
            poll_interval: DEFAULT_PORT_POLL_INTERVAL,
            reconnect_requested: false,
            reconnect_not_before: None,
            has_td07_wasapi_audio: false,
        };
        let _ = source.try_connect_now();
        source.last_poll = Some(Instant::now());
        source
    }

    /// Create a live source using Roland TD-07KV zero-setup defaults (`["TD-07", "Roland"]`).
    pub fn with_td07_defaults() -> Self {
        Self::new(None, vec!["TD-07".to_string(), "Roland".to_string()])
    }

    /// Supply whether a `"TD-07"` WASAPI audio output endpoint was detected by `bachsmith-app`
    /// so [`DriverModeHint`] can distinguish `VENDOR` (USB Audio+MIDI) from `GENERIC` (MIDI-only).
    pub fn set_td07_wasapi_audio_detected(&mut self, detected: bool) {
        self.has_td07_wasapi_audio = detected;
        if let MidiConnectionState::Connected {
            port_name,
            driver_mode_hint,
        } = &mut self.state
        {
            *driver_mode_hint = compute_driver_mode_hint(port_name, detected);
        }
    }

    /// Override the background port health poll interval (defaults to 1 second).
    pub fn set_poll_interval(&mut self, interval: Duration) {
        self.poll_interval = interval;
    }

    /// Session origin [`Instant`] used to compute `RawMidiEvent::t_ns`.
    pub fn session_origin(&self) -> Instant {
        self.session_origin
    }

    /// Perform mandatory clean WinMM teardown:
    /// 1. Transition state to [`MidiConnectionState::Disconnected`].
    /// 2. Explicitly `drop` the active `MidiInputConnection` (`midiInStop` -> `midiInReset` -> `midiInClose`).
    /// 3. Release the SPSC consumer and arm the 300 ms PnP settle timer before any reopen.
    pub fn disconnect(&mut self) {
        self.state = MidiConnectionState::Disconnected;
        self.connected_port_name = None;
        if let Some(conn) = self.connection.take() {
            drop(conn);
        }
        self.consumer = None;
        self.reconnect_not_before = Some(Instant::now() + PNP_SETTLE_DELAY);
    }

    /// Attempt an immediate port enumeration and connection using a fresh `MidiInput`
    /// and a freshly allocated 1024-slot `rtrb` ring buffer.
    ///
    /// Returns `Ok(true)` if connected, `Ok(false)` if no matching port is currently attached.
    pub fn try_connect_now(&mut self) -> Result<bool, MidiError> {
        if self.connection.is_some() {
            // Honor mandatory Windows USB PnP settle delay before reopening WinMM handle.
            self.disconnect();
            return Ok(false);
        }

        let mut midi_in =
            MidiInput::new("bachsmith-midi").map_err(|e| MidiError::BackendInit(e.to_string()))?;
        // Receive raw bytes so our callback authoritatively strips SysEx / Active Sensing (0xFE).
        midi_in.ignore(Ignore::None);

        let ports = midi_in.ports();
        let port_names: Vec<String> = ports
            .iter()
            .map(|p| midi_in.port_name(p).unwrap_or_default())
            .collect();

        let Some(port_idx) = select_live_port(
            &port_names,
            self.preferred_port_name.as_deref(),
            &self.preferred_patterns,
        ) else {
            self.state = MidiConnectionState::Disconnected;
            return Ok(false);
        };

        let port_name = port_names[port_idx].clone();
        self.state = MidiConnectionState::Connecting;

        let (mut producer, consumer) = RingBuffer::<RawMidiEvent>::new(RING_BUFFER_CAPACITY);
        let dropped = Arc::clone(&self.dropped_queue_full);
        let origin = self.session_origin;

        match midi_in.connect(
            &ports[port_idx],
            "bachsmith-midi-in",
            move |_stamp, bytes, _| {
                // First instruction: stamp monotonic QPC clock (never use WinMM dwParam2).
                let received_at = Instant::now();
                // Real-time safe: zero heap allocations, zero locks, zero I/O, zero logging.
                if bytes.is_empty() {
                    return;
                }
                let status = bytes[0];
                // Drop System Common / SysEx (0xF0..=0xF7) and System Realtime (0xF8..=0xFF),
                // including Roland's Active Sensing (0xFE) sent every ~300 ms.
                if status >= 0xF0 {
                    return;
                }
                let t_ns = received_at
                    .saturating_duration_since(origin)
                    .as_nanos() as u64;
                let ev = RawMidiEvent {
                    received_at,
                    t_ns,
                    status,
                    data1: if bytes.len() > 1 { bytes[1] } else { 0 },
                    data2: if bytes.len() > 2 { bytes[2] } else { 0 },
                    len: bytes.len().min(3) as u8,
                };
                if producer.push(ev).is_err() {
                    dropped.fetch_add(1, Ordering::Relaxed);
                }
            },
            (),
        ) {
            Ok(conn) => {
                let driver_mode_hint =
                    compute_driver_mode_hint(&port_name, self.has_td07_wasapi_audio);
                self.connection = Some(conn);
                self.consumer = Some(consumer);
                self.connected_port_name = Some(port_name.clone());
                self.reconnect_not_before = None;
                self.state = MidiConnectionState::Connected {
                    port_name,
                    driver_mode_hint,
                };
                Ok(true)
            }
            Err(e) => {
                let msg = e.to_string();
                self.state = MidiConnectionState::Error(msg.clone());
                Err(MidiError::PortOpen(msg))
            }
        }
    }

    fn poll_connection_health(&mut self) {
        if self.reconnect_requested {
            self.reconnect_requested = false;
            self.disconnect();
            return;
        }

        if let Some(not_before) = self.reconnect_not_before {
            if Instant::now() < not_before {
                return;
            }
            self.reconnect_not_before = None;
            let _ = self.try_connect_now();
            self.last_poll = Some(Instant::now());
            return;
        }

        let due = self
            .last_poll
            .is_none_or(|last| last.elapsed() >= self.poll_interval);
        if !due {
            return;
        }
        self.last_poll = Some(Instant::now());

        if let Some(active_port) = self.connected_port_name.clone() {
            if let Ok(ports) = list_input_ports() {
                if !ports.iter().any(|p| p == &active_port) {
                    // USB unplug detected: tear down WinMM handle cleanly and wait 300 ms settle.
                    self.disconnect();
                }
            }
        } else {
            let _ = self.try_connect_now();
        }
    }
}

impl Drop for WinMmMidiSource {
    fn drop(&mut self) {
        // Explicitly drop the WinMM connection before releasing the ring-buffer consumer.
        if let Some(conn) = self.connection.take() {
            drop(conn);
        }
        self.consumer = None;
    }
}

impl MidiInputSource for WinMmMidiSource {
    fn drain_raw(&mut self, out: &mut Vec<RawMidiEvent>) -> usize {
        let mut count = 0;
        if let Some(consumer) = self.consumer.as_mut() {
            while let Ok(ev) = consumer.pop() {
                out.push(ev);
                count += 1;
            }
        }
        self.poll_connection_health();
        count
    }

    fn connection_state(&self) -> MidiConnectionState {
        self.state.clone()
    }

    fn dropped_count(&self) -> u64 {
        self.dropped_queue_full.load(Ordering::Relaxed)
    }

    fn request_reconnect(&mut self) {
        self.reconnect_requested = true;
    }

    fn set_preferred_port(&mut self, port_name: Option<String>) {
        let cleaned = port_name.and_then(|s| {
            let t = s.trim().to_string();
            if t.is_empty() {
                None
            } else {
                Some(t)
            }
        });
        self.preferred_port_name = cleaned;
        if self.connection.is_some() {
            self.disconnect();
        } else {
            self.reconnect_not_before = None;
            let _ = self.try_connect_now();
            self.last_poll = Some(Instant::now());
        }
    }
}

fn compute_driver_mode_hint(port_name: &str, has_td07_wasapi_audio: bool) -> DriverModeHint {
    if is_td07_port(port_name) {
        if has_td07_wasapi_audio {
            DriverModeHint::VendorUsbAudioAndMidi
        } else {
            DriverModeHint::GenericMidiOnly
        }
    } else {
        DriverModeHint::Unknown
    }
}
