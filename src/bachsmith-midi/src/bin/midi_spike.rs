//! M1 Spike 002 CLI: enumerate MIDI ports, replay `.jsonl` captures deterministically,
//! or record live Roland TD-07KV USB MIDI hits with dispatch latency telemetry.

use bachsmith_midi::{
    is_td07_port, list_input_ports, read_capture_jsonl, CaptureRecord, CaptureWriter, HiHatState,
    HitMapper, LatencySummary, MidiConnectionState, MidiHitEvent, MidiInputPipeline,
    MidiInputSource, PadMappingConfig, RawMidiEvent, ReplayMidiSource, ReplayMode,
    WinMmMidiSource, RING_BUFFER_CAPACITY,
};
use rtrb::RingBuffer;
use std::collections::BTreeMap;
use std::env;
use std::path::PathBuf;
use std::process::ExitCode;
use std::thread;
use std::time::{Duration, Instant};

enum Command {
    Help,
    ListPorts,
    Replay {
        capture: PathBuf,
        mapping: PathBuf,
    },
    Capture {
        out: PathBuf,
        mapping: PathBuf,
        port_filter: Option<String>,
        seconds: u64,
    },
}

fn main() -> ExitCode {
    let args: Vec<String> = env::args().skip(1).collect();
    let cmd = match parse_args(&args) {
        Ok(cmd) => cmd,
        Err(msg) => {
            eprintln!("error: {msg}");
            eprintln!();
            print_usage();
            return ExitCode::from(2);
        }
    };

    match cmd {
        Command::Help => {
            print_usage();
            ExitCode::SUCCESS
        }
        Command::ListPorts => run_list_ports(),
        Command::Replay { capture, mapping } => run_replay(&capture, &mapping),
        Command::Capture {
            out,
            mapping,
            port_filter,
            seconds,
        } => run_capture(&out, &mapping, port_filter, seconds),
    }
}

fn print_usage() {
    println!("Bachsmith Spike 002 MIDI CLI (bachsmith-midi)");
    println!();
    println!("USAGE:");
    println!("  midi_spike --list-ports");
    println!("  midi_spike --replay <capture.jsonl> --mapping <mapping.json>");
    println!(
        "  midi_spike --capture <out.jsonl> --mapping <mapping.json> [--port <substring>] [--seconds <n>]"
    );
}

fn parse_args(args: &[String]) -> Result<Command, String> {
    if args.is_empty() || args.iter().any(|a| a == "-h" || a == "--help") {
        return Ok(Command::Help);
    }

    let mut list_ports = false;
    let mut replay: Option<PathBuf> = None;
    let mut capture: Option<PathBuf> = None;
    let mut mapping: Option<PathBuf> = None;
    let mut port_filter: Option<String> = None;
    let mut seconds: u64 = 30;

    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--list-ports" => {
                list_ports = true;
                i += 1;
            }
            "--replay" => {
                let val = args
                    .get(i + 1)
                    .ok_or_else(|| "--replay requires a <capture.jsonl> path".to_string())?;
                replay = Some(PathBuf::from(val));
                i += 2;
            }
            "--capture" => {
                let val = args
                    .get(i + 1)
                    .ok_or_else(|| "--capture requires an <out.jsonl> path".to_string())?;
                capture = Some(PathBuf::from(val));
                i += 2;
            }
            "--mapping" => {
                let val = args
                    .get(i + 1)
                    .ok_or_else(|| "--mapping requires a <mapping.json> path".to_string())?;
                mapping = Some(PathBuf::from(val));
                i += 2;
            }
            "--port" => {
                let val = args
                    .get(i + 1)
                    .ok_or_else(|| "--port requires a substring argument".to_string())?;
                port_filter = Some(val.clone());
                i += 2;
            }
            "--seconds" => {
                let val = args
                    .get(i + 1)
                    .ok_or_else(|| "--seconds requires an integer duration".to_string())?;
                seconds = val
                    .parse::<u64>()
                    .map_err(|_| format!("invalid --seconds value: {val}"))?;
                i += 2;
            }
            other => return Err(format!("unknown argument: {other}")),
        }
    }

    if list_ports {
        return Ok(Command::ListPorts);
    }
    if let Some(capture_path) = replay {
        let mapping_path =
            mapping.ok_or_else(|| "--replay requires --mapping <mapping.json>".to_string())?;
        return Ok(Command::Replay {
            capture: capture_path,
            mapping: mapping_path,
        });
    }
    if let Some(out_path) = capture {
        let mapping_path =
            mapping.ok_or_else(|| "--capture requires --mapping <mapping.json>".to_string())?;
        return Ok(Command::Capture {
            out: out_path,
            mapping: mapping_path,
            port_filter,
            seconds,
        });
    }

    Err("specify one of --list-ports, --replay, or --capture".to_string())
}

fn run_list_ports() -> ExitCode {
    match list_input_ports() {
        Ok(ports) => {
            println!("MIDI input ports ({} found):", ports.len());
            if ports.is_empty() {
                println!("  (none detected — connect Roland TD-07KV via USB and retry)");
            } else {
                for (idx, name) in ports.iter().enumerate() {
                    if is_td07_port(name) {
                        println!("  [{idx}] {name}  <-- [TD-07 MATCH]");
                    } else {
                        println!("  [{idx}] {name}");
                    }
                }
            }
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("failed to enumerate MIDI input ports: {e}");
            ExitCode::FAILURE
        }
    }
}

fn run_replay(capture_path: &PathBuf, mapping_path: &PathBuf) -> ExitCode {
    let config = match PadMappingConfig::from_json_path(mapping_path) {
        Ok(cfg) => cfg,
        Err(e) => {
            eprintln!("failed to load mapping {}: {e}", mapping_path.display());
            return ExitCode::FAILURE;
        }
    };
    let records = match read_capture_jsonl(capture_path) {
        Ok(recs) => recs,
        Err(e) => {
            eprintln!("failed to read capture {}: {e}", capture_path.display());
            return ExitCode::FAILURE;
        }
    };

    // 1. Run deterministic ReplayMidiSource + MidiInputPipeline pass (VirtualClock).
    let anchor = Instant::now();
    let mut replay_source = ReplayMidiSource::from_records(
        records.clone(),
        capture_path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("capture.jsonl"),
        anchor,
        ReplayMode::VirtualClock,
    );
    replay_source.advance_to_end();

    let mut pipeline = match MidiInputPipeline::new(Box::new(replay_source), config.clone()) {
        Ok(p) => p,
        Err(e) => {
            eprintln!("failed to initialize MIDI pipeline: {e}");
            return ExitCode::FAILURE;
        }
    };
    let mut pipeline_hits = Vec::with_capacity(records.len());
    pipeline.poll_hits(&mut pipeline_hits, true);
    let pipeline_stats = pipeline.stats();

    // 2. Run per-record SPSC rtrb + HitMapper pass for 1:1 label checks and software dispatch latency.
    let (mut producer, mut consumer) = RingBuffer::<RawMidiEvent>::new(RING_BUFFER_CAPACITY);
    let mut mapper = match HitMapper::new(config) {
        Ok(m) => m,
        Err(e) => {
            eprintln!("failed to initialize HitMapper: {e}");
            return ExitCode::FAILURE;
        }
    };

    let mut pad_zone_counts: BTreeMap<String, usize> = BTreeMap::new();
    let mut lane_counts: BTreeMap<String, usize> = BTreeMap::new();
    let mut latency_samples_ms: Vec<f64> = Vec::with_capacity(records.len());
    let mut dropped_events: u64 = 0;
    let mut labels_checked: usize = 0;
    let mut labels_matched: usize = 0;
    let mut label_mismatches: Vec<String> = Vec::new();

    for (idx, rec) in records.iter().enumerate() {
        let prev_debounced = mapper.stats().debounced_hits;
        let stamped_at = Instant::now();
        let raw = RawMidiEvent {
            received_at: stamped_at,
            t_ns: rec.t_ns,
            status: rec.status,
            data1: rec.data1,
            data2: rec.data2,
            len: 3,
        };

        if producer.push(raw).is_err() {
            dropped_events += 1;
            continue;
        }

        let popped = match consumer.pop() {
            Ok(ev) => ev,
            Err(_) => continue,
        };
        let mapped = mapper.process_raw(popped, true);
        let consumed_at = Instant::now();

        if let Some(hit) = mapped {
            let dispatch_ms = consumed_at
                .saturating_duration_since(hit.received_at)
                .as_secs_f64()
                * 1000.0;
            latency_samples_ms.push(dispatch_ms);

            let pad_zone = format_pad_zone_key(&hit);
            *pad_zone_counts.entry(pad_zone).or_insert(0) += 1;

            let lane_key = match hit.lane {
                Some(lane) => lane.as_str().to_string(),
                None => "<none>".to_string(),
            };
            *lane_counts.entry(lane_key).or_insert(0) += 1;
        }

        if let Some(expected_label) = rec.label.as_deref() {
            labels_checked += 1;
            let matched = if expected_label.starts_with("hihat_cc4") {
                popped.is_cc4() && mapper.latest_cc4() == Some(rec.data2)
            } else if expected_label.starts_with("debounce_") {
                mapped.is_none() && mapper.stats().debounced_hits == prev_debounced + 1
            } else if let Some(hit) = mapped {
                label_matches_hit(expected_label, &hit)
            } else {
                false
            };

            if matched {
                labels_matched += 1;
            } else {
                label_mismatches.push(format!(
                    "record #{idx} (t_ns={}, note={}): expected '{expected_label}', got {:?}",
                    rec.t_ns,
                    rec.data1,
                    mapped.map(|h| format_pad_zone_key(&h))
                ));
            }
        }
    }

    println!("=== Spike 002 Replay Report ===");
    println!("Capture records : {}", records.len());
    println!("Hits emitted    : {}", pipeline_stats.hits_emitted);
    println!("CC4 updates     : {}", pipeline_stats.cc4_updates);
    println!("Debounced hits  : {}", pipeline_stats.debounced_hits);
    println!("Below min vel   : {}", pipeline_stats.below_min_velocity);
    println!("Unmapped notes  : {}", pipeline_stats.unmapped_notes);
    println!();

    println!("Parsed Pad / Zone Counts:");
    for (key, count) in &pad_zone_counts {
        println!("  {key:<24} {count}");
    }
    println!();

    println!("Resolved Lane Counts:");
    for (lane, count) in &lane_counts {
        println!("  {lane:<16} {count}");
    }
    println!();

    if labels_checked > 0 {
        let pct = (labels_matched as f64 / labels_checked as f64) * 100.0;
        println!("Label Check: {labels_matched}/{labels_checked} matched ({pct:.1}%)");
        for mismatch in &label_mismatches {
            eprintln!("  MISMATCH: {mismatch}");
        }
    } else {
        println!("Label Check: (no labeled records in capture)");
    }
    println!();

    print_latency_report(&latency_samples_ms, dropped_events, "replay-rtrb");

    if !label_mismatches.is_empty() {
        ExitCode::FAILURE
    } else {
        ExitCode::SUCCESS
    }
}

fn run_capture(
    out_path: &PathBuf,
    mapping_path: &PathBuf,
    port_filter: Option<String>,
    seconds: u64,
) -> ExitCode {
    let config = match PadMappingConfig::from_json_path(mapping_path) {
        Ok(cfg) => cfg,
        Err(e) => {
            eprintln!("failed to load mapping {}: {e}", mapping_path.display());
            return ExitCode::FAILURE;
        }
    };

    let patterns = match port_filter {
        Some(sub) => vec![sub],
        None => config.preferred_port_patterns.clone(),
    };

    let source = WinMmMidiSource::new(None, patterns.clone());
    match source.connection_state() {
        MidiConnectionState::Connected {
            port_name,
            driver_mode_hint,
        } => {
            println!("Connected to MIDI input port: {port_name} ({driver_mode_hint:?})");
        }
        other => {
            println!("No matching USB MIDI drum kit detected ({other:?}).");
            println!("Searched port patterns: {patterns:?}");
            if let Ok(ports) = list_input_ports() {
                if ports.is_empty() {
                    println!("Available MIDI input ports: none");
                } else {
                    println!("Available MIDI input ports:");
                    for (idx, p) in ports.iter().enumerate() {
                        println!("  [{idx}] {p}");
                    }
                }
            }
            println!(
                "Tip: plug in the Roland TD-07KV via USB, or test without hardware using --replay."
            );
            return ExitCode::SUCCESS;
        }
    }

    let mut writer = match CaptureWriter::create(out_path) {
        Ok(w) => w,
        Err(e) => {
            eprintln!("failed to open capture output {}: {e}", out_path.display());
            return ExitCode::FAILURE;
        }
    };

    let mut pipeline = match MidiInputPipeline::new(Box::new(source), config) {
        Ok(p) => p,
        Err(e) => {
            eprintln!("failed to initialize MIDI pipeline: {e}");
            return ExitCode::FAILURE;
        }
    };

    println!(
        "Capturing live MIDI for {seconds}s -> {} (1 ms poll cadence)...",
        out_path.display()
    );
    let start = Instant::now();
    let deadline = start + Duration::from_secs(seconds);
    let mut raw_buf: Vec<RawMidiEvent> = Vec::with_capacity(64);
    let mut hit_buf: Vec<MidiHitEvent> = Vec::with_capacity(64);
    let mut latency_samples_ms: Vec<f64> = Vec::new();

    while Instant::now() < deadline {
        raw_buf.clear();
        hit_buf.clear();
        pipeline.poll_hits_with_raw(&mut raw_buf, &mut hit_buf, true);
        let consumed_at = Instant::now();

        for raw in &raw_buf {
            let rec = CaptureRecord::from_raw(raw, None);
            if let Err(e) = writer.write_record(&rec) {
                eprintln!("warning: failed to write capture record: {e}");
            }
        }

        for hit in &hit_buf {
            let dispatch_ms = consumed_at
                .saturating_duration_since(hit.received_at)
                .as_secs_f64()
                * 1000.0;
            latency_samples_ms.push(dispatch_ms);
            println!(
                "t={:>8.3}s note={:>3} vel={:>3} pad={:<7} zone={:<11} lane={:<6} hh={:<11} cc4={:<3} dispatch={:.3}ms",
                hit.t_ns as f64 / 1_000_000_000.0,
                hit.note,
                hit.velocity,
                hit.pad.map_or("unmapped", |p| p.as_str()),
                hit.zone.map_or("-", |z| z.as_str()),
                hit.lane.map_or("none", |l| l.as_str()),
                hit.hihat_state.map_or("-", |h| h.as_str()),
                hit.hihat_pedal_cc4
                    .map_or_else(|| "-".to_string(), |v| v.to_string()),
                dispatch_ms,
            );
        }

        thread::sleep(Duration::from_millis(1));
    }

    if let Err(e) = writer.flush() {
        eprintln!("warning: failed to flush capture file: {e}");
    }

    let stats = pipeline.stats();
    println!();
    println!("=== Spike 002 Live Capture Summary ===");
    println!("Raw records logged : {}", writer.records_written());
    println!("Hits emitted       : {}", stats.hits_emitted);
    println!("CC4 updates        : {}", stats.cc4_updates);
    println!("Debounced hits     : {}", stats.debounced_hits);
    println!("Below min vel      : {}", stats.below_min_velocity);
    println!("Unmapped notes     : {}", stats.unmapped_notes);
    println!();
    print_latency_report(&latency_samples_ms, stats.dropped_queue_full, "midir-winmm");

    ExitCode::SUCCESS
}

fn print_latency_report(samples_ms: &[f64], dropped_events: u64, backend: &str) {
    println!("Latency Report (os={}, backend={backend}):", env::consts::OS);
    match LatencySummary::from_samples(samples_ms, dropped_events) {
        Some(summary) => {
            println!("  count          : {}", summary.count);
            println!("  median_ms      : {:.4}", summary.median_ms);
            println!("  p95_ms         : {:.4}", summary.p95_ms);
            println!("  max_ms         : {:.4}", summary.max_ms);
            println!("  dropped_events : {}", summary.dropped_events);
        }
        None => {
            println!("  count          : 0");
            println!("  dropped_events : {dropped_events}");
        }
    }
}

fn format_pad_zone_key(hit: &MidiHitEvent) -> String {
    match (hit.pad, hit.zone, hit.hihat_state) {
        (Some(pad), Some(zone), Some(HiHatState::Open)) => {
            format!("{}_open_{}", pad.as_str(), zone.as_str())
        }
        (Some(pad), Some(zone), Some(HiHatState::Closed)) => {
            format!("{}_closed_{}", pad.as_str(), zone.as_str())
        }
        (Some(pad), Some(_), Some(HiHatState::PedalClose)) => {
            format!("{}_pedal_close", pad.as_str())
        }
        (Some(pad), Some(zone), _) => format!("{}_{}", pad.as_str(), zone.as_str()),
        _ => format!("unmapped_note_{}", hit.note),
    }
}

fn label_matches_hit(expected_label: &str, hit: &MidiHitEvent) -> bool {
    let normalized = expected_label
        .strip_prefix("simultaneous_")
        .or_else(|| expected_label.strip_prefix("ghost_"))
        .or_else(|| expected_label.strip_prefix("soft_"))
        .unwrap_or(expected_label);

    let full = format_pad_zone_key(hit);
    if normalized == full {
        return true;
    }

    // Allow concise single-zone pad aliases such as "kick", "tom1", "tom2", "tom3".
    if let (Some(pad), Some(zone)) = (hit.pad, hit.zone) {
        if zone.as_str() == "head" && normalized == pad.as_str() {
            return true;
        }
    }
    false
}
