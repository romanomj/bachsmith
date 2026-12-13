use std::env;
use std::fs;
use std::path::PathBuf;
use std::process::ExitCode;

use bachsmith_chart::{
    merge_and_validate, parse_chart_str, parse_overrides_str, resolve_audio_path,
};

struct CliArgs {
    chart_path: PathBuf,
    overrides_path: Option<PathBuf>,
    check_audio: bool,
}

fn print_usage() {
    eprintln!(
        "Usage: validate_chart <path/to/chart.json> [--overrides <path/to/chart.overrides.json>] [--check-audio]"
    );
}

fn parse_args() -> Result<Option<CliArgs>, String> {
    let mut args = env::args_os().skip(1);
    let mut chart_path: Option<PathBuf> = None;
    let mut overrides_path: Option<PathBuf> = None;
    let mut check_audio = false;

    while let Some(arg) = args.next() {
        let arg_str = arg.to_string_lossy().into_owned();
        match arg_str.as_str() {
            "-h" | "--help" => {
                print_usage();
                return Ok(None);
            }
            "--overrides" => {
                let Some(path) = args.next() else {
                    return Err("missing path argument after --overrides".to_string());
                };
                overrides_path = Some(PathBuf::from(path));
            }
            "--check-audio" => {
                check_audio = true;
            }
            flag if flag.starts_with('-') => {
                return Err(format!("unknown flag '{flag}'"));
            }
            _ => {
                if chart_path.is_some() {
                    return Err(format!("unexpected extra positional argument '{arg_str}'"));
                }
                chart_path = Some(PathBuf::from(arg));
            }
        }
    }

    let Some(chart_path) = chart_path else {
        return Err("missing required <path/to/chart.json> argument".to_string());
    };

    Ok(Some(CliArgs {
        chart_path,
        overrides_path,
        check_audio,
    }))
}

fn run(cli: CliArgs) -> Result<(), String> {
    let raw_chart = fs::read_to_string(&cli.chart_path)
        .map_err(|err| format!("failed to read chart file '{}': {err}", cli.chart_path.display()))?;
    let chart = parse_chart_str(&raw_chart).map_err(|err| err.to_string())?;

    let overrides = if let Some(ref ovr_path) = cli.overrides_path {
        let raw_ovr = fs::read_to_string(ovr_path).map_err(|err| {
            format!(
                "failed to read overrides file '{}': {err}",
                ovr_path.display()
            )
        })?;
        Some(parse_overrides_str(&raw_ovr).map_err(|err| err.to_string())?)
    } else {
        None
    };

    let loaded = merge_and_validate(chart, overrides).map_err(|err| err.to_string())?;

    if cli.check_audio {
        let song_dir = cli
            .chart_path
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or_else(|| std::path::Path::new("."));
        resolve_audio_path(song_dir, &loaded.effective.song.audio_file)
            .map_err(|err| err.to_string())?;
    }

    let eff = &loaded.effective;
    let lanes_display: Vec<&'static str> = eff.active_lanes.iter().map(|l| l.as_str()).collect();

    println!("OK: {}", eff.song.title);
    println!("  source: {}", eff.song.chart_source);
    println!("  duration_s: {:.3}", eff.song.duration_s);
    println!("  notes: {}", eff.notes.len());
    println!("  active_lanes: [{}]", lanes_display.join(", "));
    println!(
        "  effective_audio_offset_s: {:.3}",
        eff.effective_audio_offset_s
    );
    println!("  pre_roll_s: {:.3}", eff.pre_roll_s);
    println!("  warnings: {}", loaded.warnings.len());
    for warning in &loaded.warnings {
        println!("  WARN: {warning}");
    }

    Ok(())
}

fn main() -> ExitCode {
    match parse_args() {
        Ok(None) => ExitCode::SUCCESS,
        Ok(Some(cli)) => match run(cli) {
            Ok(()) => ExitCode::SUCCESS,
            Err(err) => {
                eprintln!("ERROR: {err}");
                ExitCode::FAILURE
            }
        },
        Err(err) => {
            eprintln!("ERROR: {err}");
            print_usage();
            ExitCode::FAILURE
        }
    }
}
