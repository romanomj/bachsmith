//! Unified song library combining auto-discovered local songs from `songs/`
//! with the 3 built-in synthetic fixtures as an always-available fallback.

use std::path::{Path, PathBuf};

use bachsmith_chart::{discover_songs, load_song_chart, EffectiveChart};

use crate::fixtures::{load_fixture, FixtureId};

/// A playable song entry in the runtime library (either a real local song with backing audio
/// or a built-in synthetic fixture).
#[derive(Debug, Clone)]
pub struct SongEntry {
    pub slug: String,
    pub chart: EffectiveChart,
    pub audio_path: Option<PathBuf>,
    pub is_synthetic: bool,
}

/// Unified ordered library of playable songs:
/// 1. All valid discovered local songs from `songs/` (`"Nighthawk"` first if present, then
///    alphabetically by title).
/// 2. Followed by the 3 built-in synthetic fixtures (`audio_path: None`).
#[derive(Debug, Clone)]
pub struct SongLibrary {
    entries: Vec<SongEntry>,
    local_count: usize,
}

impl SongLibrary {
    /// Auto-discover local songs from `./songs` (walking up 1–2 parent dirs if launched from
    /// a subdirectory), followed by the 3 built-in synthetic fixtures.
    pub fn discover_default() -> Self {
        let root = find_songs_dir();
        Self::from_songs_dir(root.as_deref())
    }

    /// Build a unified `SongLibrary` from an optional `songs/` directory plus the 3 built-in
    /// synthetic fixtures. Always contains at least the 3 synthetic fixtures.
    pub fn from_songs_dir(songs_dir: Option<&Path>) -> Self {
        let mut entries = Vec::new();

        if let Some(root) = songs_dir {
            let discovered = discover_songs(root);
            for song in discovered {
                match load_song_chart(&song.dir) {
                    Ok(loaded) => {
                        entries.push(SongEntry {
                            slug: song.slug,
                            chart: loaded.effective,
                            audio_path: Some(song.audio_path),
                            is_synthetic: false,
                        });
                    }
                    Err(err) => {
                        eprintln!(
                            "bachsmith-render: skipping local song '{}' ({err})",
                            song.slug
                        );
                    }
                }
            }

            entries.sort_by(|a, b| {
                let a_prio = nighthawk_priority(&a.chart.song.title, &a.slug);
                let b_prio = nighthawk_priority(&b.chart.song.title, &b.slug);
                a_prio
                    .cmp(&b_prio)
                    .then_with(|| {
                        a.chart
                            .song
                            .title
                            .to_ascii_lowercase()
                            .cmp(&b.chart.song.title.to_ascii_lowercase())
                    })
                    .then_with(|| a.slug.to_ascii_lowercase().cmp(&b.slug.to_ascii_lowercase()))
            });
        }

        let local_count = entries.len();

        for fixture_id in FixtureId::ALL {
            entries.push(SongEntry {
                slug: fixture_id.slug().to_string(),
                chart: load_fixture(fixture_id),
                audio_path: None,
                is_synthetic: true,
            });
        }

        Self {
            entries,
            local_count,
        }
    }

    /// Default startup song index:
    /// - `0` (Nighthawk if present, else first local song) whenever local songs exist.
    /// - Index of `SyntheticMarchStudy` (`1`) when running with only built-in synthetic fixtures.
    pub fn default_index(&self) -> usize {
        if self.local_count > 0 {
            0
        } else if self.entries.len() > 1 {
            1
        } else {
            0
        }
    }

    pub fn get(&self, index: usize) -> Option<&SongEntry> {
        self.entries.get(index)
    }

    pub fn entries(&self) -> &[SongEntry] {
        &self.entries
    }

    pub fn index_of_slug(&self, slug: &str) -> Option<usize> {
        self.entries
            .iter()
            .position(|entry| entry.slug.eq_ignore_ascii_case(slug))
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn local_count(&self) -> usize {
        self.local_count
    }

    pub fn next_index(&self, current: usize) -> usize {
        if self.entries.is_empty() {
            return 0;
        }
        (current + 1) % self.entries.len()
    }

    pub fn prev_index(&self, current: usize) -> usize {
        if self.entries.is_empty() {
            return 0;
        }
        (current + self.entries.len() - 1) % self.entries.len()
    }
}

/// Locate the `songs/` directory by checking `./songs` (and parent dirs of CWD) first,
/// then walking up parent directories of the running executable (supporting Windows shortcuts,
/// taskbar pins, and portable release folders).
pub fn find_songs_dir() -> Option<PathBuf> {
    if let Ok(cwd) = std::env::current_dir() {
        let mut dir = Some(cwd.as_path());
        for _ in 0..=2 {
            let Some(current) = dir else {
                break;
            };
            let candidate = current.join("songs");
            if candidate.is_dir() {
                return Some(candidate);
            }
            dir = current.parent();
        }
    }

    if let Ok(exe_path) = std::env::current_exe() {
        let mut dir = exe_path.parent();
        for _ in 0..=3 {
            let Some(current) = dir else {
                break;
            };
            let candidate = current.join("songs");
            if candidate.is_dir() {
                return Some(candidate);
            }
            dir = current.parent();
        }
    }

    for rel in ["songs", "../songs", "../../songs"] {
        let candidate = PathBuf::from(rel);
        if candidate.is_dir() {
            return Some(candidate);
        }
    }

    None
}

fn nighthawk_priority(title: &str, slug: &str) -> u8 {
    if slug.eq_ignore_ascii_case("nighthawk") {
        0
    } else if title.to_ascii_lowercase().contains("nighthawk")
        || slug.to_ascii_lowercase().contains("nighthawk")
    {
        1
    } else {
        2
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::sync::atomic::{AtomicU64, Ordering};

    static TEST_DIR_SEQ: AtomicU64 = AtomicU64::new(0);

    fn make_temp_songs_root(label: &str) -> PathBuf {
        let seq = TEST_DIR_SEQ.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!(
            "bachsmith_render_lib_{label}_{}_{}",
            std::process::id(),
            seq
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).expect("create temp songs root");
        dir
    }

    fn write_minimal_song(root: &Path, slug: &str, title: &str) {
        let song_dir = root.join(slug);
        fs::create_dir_all(&song_dir).expect("create song dir");
        fs::write(song_dir.join("backing.wav"), b"RIFF0000WAVE").expect("write dummy wav");

        let chart_json = format!(
            r#"{{
  "format_version": "1.0-draft",
  "song": {{
    "title": "{title}",
    "audio_file": "backing.wav",
    "duration_s": 8.0,
    "chart_source": "synthetic",
    "active_lanes": ["snare", "kick"]
  }},
  "timing": {{
    "audio_offset_s": 0.0,
    "pre_roll_s": 1.5,
    "tempo_map": [
      {{ "time_s": 0.0, "bpm": 120.0, "time_signature": "4/4" }}
    ]
  }},
  "notes": [
    {{
      "id": "n0001",
      "time_s": 1.0,
      "lane": "kick",
      "source_instrument": "kick drum",
      "note_type": "hit",
      "velocity": 0.9,
      "confidence": 1.0
    }},
    {{
      "id": "n0002",
      "time_s": 1.5,
      "lane": "snare",
      "source_instrument": "snare drum",
      "note_type": "hit",
      "velocity": 0.85,
      "confidence": 1.0
    }}
  ]
}}"#
        );
        fs::write(song_dir.join("chart.json"), chart_json).expect("write chart.json");
    }

    #[test]
    fn song_library_falls_back_to_synthetic_fixtures_when_dir_has_no_songs() {
        let empty_root = make_temp_songs_root("empty");
        let missing_root = empty_root.join("does_not_exist");

        for lib in [
            SongLibrary::from_songs_dir(None),
            SongLibrary::from_songs_dir(Some(&empty_root)),
            SongLibrary::from_songs_dir(Some(&missing_root)),
        ] {
            assert_eq!(lib.local_count(), 0);
            assert_eq!(lib.len(), 3);
            assert_eq!(lib.default_index(), 1);
            assert_eq!(
                lib.get(lib.default_index()).unwrap().chart.song.title,
                "Synthetic March Study No. 1"
            );
            for idx in 0..lib.len() {
                let entry = lib.get(idx).unwrap();
                assert!(entry.is_synthetic);
                assert!(entry.audio_path.is_none());
            }
            assert_eq!(lib.next_index(2), 0);
            assert_eq!(lib.prev_index(0), 2);
        }

        let _ = fs::remove_dir_all(&empty_root);
    }

    #[test]
    fn song_library_orders_nighthawk_first_then_alphabetical_then_synthetic() {
        let root = make_temp_songs_root("ordered");
        write_minimal_song(&root, "zebra-piece", "Zebra Fanfare");
        write_minimal_song(&root, "alpha-piece", "Alpha March");
        write_minimal_song(&root, "nighthawk-percussion-1", "Nighthawk (Percussion 1)");
        write_minimal_song(&root, "nighthawk", "Nighthawk (Percussion 2)");

        let lib = SongLibrary::from_songs_dir(Some(&root));
        assert_eq!(lib.local_count(), 4);
        assert_eq!(lib.len(), 7);
        assert_eq!(lib.default_index(), 0);

        assert_eq!(lib.get(0).unwrap().chart.song.title, "Nighthawk (Percussion 2)");
        assert!(lib.get(0).unwrap().audio_path.is_some());
        assert!(!lib.get(0).unwrap().is_synthetic);

        assert_eq!(lib.get(1).unwrap().chart.song.title, "Nighthawk (Percussion 1)");
        assert!(lib.get(1).unwrap().audio_path.is_some());

        assert_eq!(lib.get(2).unwrap().chart.song.title, "Alpha March");
        assert!(lib.get(2).unwrap().audio_path.is_some());

        assert_eq!(lib.get(3).unwrap().chart.song.title, "Zebra Fanfare");
        assert!(lib.get(3).unwrap().audio_path.is_some());

        // Built-in synthetic fixtures follow all local songs
        assert!(lib.get(4).unwrap().is_synthetic);
        assert!(lib.get(4).unwrap().audio_path.is_none());
        assert!(lib.get(5).unwrap().is_synthetic);
        assert!(lib.get(6).unwrap().is_synthetic);

        let _ = fs::remove_dir_all(&root);
    }
}
