# M0 Stack Proposal

> **Status: DECIDED (2026-12-11) — Option A (Rust Native Stack with Bevy) Selected.**
> Recorded in [decisions.md](decisions.md). Keep `src/` clean until Phase 2 interface contracts (chart format, MIDI hit events, pad mapping, audio clock) are locked.

---

## 1. Executive Summary of Locked Constraints

This proposal evaluates candidate stacks against the locked decisions in [decisions.md](decisions.md) (2026-12-10 and 2026-12-11) and the derived engineering constraints across MIDI hardware, chart preparation, and live Vector Arcade gameplay:

| Domain | Locked Requirement / Constraint |
| --- | --- |
| **Platform & Runtime** | **Windows 11 desktop primary** (cross-platform desktop nice-to-have later). **100% local, zero-cost runtime**—zero paid services, accounts, or cloud calls when playing. Public **MIT-licensed** repository. |
| **Zero-Setup TV UX** | Connected to a living-room 16:9 TV (1080p–4K, often at 200%–300% Windows DPI scaling) beside a Roland TD-07KV kit. Fast cold start, near-zero setup ("pick a song, plug in, play"), hands-free navigation (drum pads / keyboard / gamepad), 10-foot legible HUD. |
| **USB MIDI Input (TD-07KV)** | Native Windows callback-driven MIDI (**WinMM** or **WinRT / Windows MIDI Services**) stamping hits immediately on the callback thread with a monotonic clock (`QueryPerformanceCounter` / `Instant`), never polled on the 60 Hz render loop. Target **<5 ms median / <10 ms p95** arrival-to-event latency. Non-blocking queue safe for simultaneous bursts (kick + snare + crash + hi-hat CC4 within 1–2 ms), raw note/velocity/CC4 retained even with easy-mode boolean hi-hat, crosstalk debounce, auto-detect `"TD-07"` port + runtime USB hot-plug recovery with clean WinMM handle teardown. |
| **Audio Routing & Slow-Down** | **Backing track only** routed to the TD-07KV (USB Audio or aux) via **WASAPI shared mode** with selectable, persisted output device (no ASIO-only dependency; drummer hears zero-latency kit audio in TD-07KV headphones). Native **MP3 + WAV** decoding (**OGG + FLAC** ideal) with **sample-rate conversion** to the WASAPI endpoint rate, **pitch-preserving tempo slow-down (0.5x–1.0x)** in v1, accurate original-song `time_s` playhead (<5 ms jitter at all speeds), negative pre-roll (`t < 0` for ~1 s early alien descent), clean seek. A-B looping optional/deferred. |
| **Split M7 Calibration** | Independent persisted **audio/hit offset** (USB Audio adds ~15–40 ms) and **visual offset** (living-room TV HDMI adds ~30–120 ms), anchored to physical wall-clock seconds across all slow-down speeds. |
| **Vector Arcade Visuals** | Crisp GPU-accelerated antialiased 2D vector geometry (SDF shaders or MSAA), multi-pass HDR bloom/glow, additive particles, locked **≥60 fps** presentation on 1080p–4K TVs without garbage-collection hitches. |
| **Two-Persona Boundary** | Strict file-only boundary between offline prep (`tools/`, Python/OMR/alignment) and live runtime (`src/`) via local gitignored `songs/<piece>/` folders (`chart.json` + relative audio file; optional `chart.overrides.json` + in-app ±10 ms nudge are a *proposed M3/M6 seam*, not yet locked). Zero Python, ML, or FFmpeg runtime dependencies in `src/`. |
| **Development Mode** | Built in a **multi-agent AI swarming** workflow (Gemini + Antigravity agents working in parallel on M1–M7). Clean module boundaries, compiler-checked interfaces, and headless unit testing without GPU/MIDI hardware are first-class advantages. |

### Licensing Guardrail for Pitch-Preserving Time-Stretching

Because Bachsmith is a public **MIT-licensed** repository with a **zero-cost** constraint, audio DSP library licenses matter directly:

- **Signalsmith Stretch — MIT License:** Header-only C++11 phase-vocoder time-stretcher with strong transient preservation and high musical quality on polyphonic concert band mixes (winds + brass + percussion). Zero licensing friction for MIT code.
- **SoundTouch — LGPL v2.1:** Weak copyleft (time-domain WSOLA). Permissible in an MIT app **only** when kept dynamically linked (separate unmodified DLL, not statically merged into a single binary) so users can replace it. Musical quality on dense polyphonic brass/winds is generally slightly softer/phasier below 0.75x than Signalsmith Stretch.
- **Rubber Band Library — GPL v2+ (or paid commercial license):** **Excluded.** Linking GPL v2+ code requires relicensing the combined work under GPL, contradicting the repo's MIT decision without purchasing a paid license.

### Pre-Decoded PCM & Accurate Playhead Math (Applies Across All 3 Options)

Two audio-engineering choices prevent an entire class of rhythm-game bugs regardless of stack:

1. **Pre-decode & resample to in-memory `f32` PCM on song load:**
   - A typical 5-minute concert band recording at stereo 48 kHz `f32` occupies only **~115 MB RAM** (even a 10-minute piece is ~230 MB).
   - Decoding and resampling once to the selected WASAPI endpoint's native sample rate `sr` (typically 48 kHz on Windows 11, preventing 44.1 kHz MP3/WAV tracks from playing **8.8% fast and sharp**) eliminates streaming disk/decoder I/O hitches, bypasses `MediaFoundationReader` COM/seek quirks, and makes seeking, negative pre-roll (`t < 0`), and tempo changes completely deterministic.
2. **Exact Signalsmith Stretch playhead latency math (no unit mixing):**
   - `Signalsmith Stretch`'s `inputLatency()` is measured in **source-song samples**, whereas `outputLatency()` and the WASAPI output buffer delay are measured in **wall-clock output samples** (which advance through original song time at playback rate $r \in [0.5, 1.0]$).
   - At device sample rate $sr$ and active playback rate $r$, the audible original-song position is:
     $$\text{song\_time\_s} = \frac{\text{source\_samples\_fed} - \text{input\_latency}}{sr} - r \cdot (\text{output\_latency\_s} + \text{wasapi\_buffer\_s})$$
   - Publishing this alongside a QPC timestamp, `playing` flag, and monotonic `seek_epoch` lets the render thread interpolate smoothly between audio callbacks while discarding stale timestamps across pauses or seeks.

---

## 2. Candidate Stack Options

All three options below are genuinely viable native desktop stacks that satisfy every hard constraint above. Popular alternatives that failed critical constraints are documented briefly in Section 2.4.

---

### Option A: Rust Native Stack (`Rust + Bevy + midir + cpal/Symphonia/Rubato + Signalsmith Stretch`)

A modern, memory-safe, zero-GC native stack using Bevy strictly as the ECS, windowing, UI, and HDR Vector Arcade renderer, while bypassing `bevy_audio` in favor of dedicated real-time audio and MIDI threads communicating over lock-free ring buffers.

- **Language & Runtime / Engine:**
  - **Rust (stable)** + **Bevy** (pinned current release series, e.g., **Bevy `0.18` / `0.19`**, `MIT OR Apache-2.0`) running on `wgpu` (DirectX 12 flip-model on Windows 11).
  - **Sub-variant — Option A-Lite (Lean Pure-Rust `wgpu` + `winit` without Bevy):** Keeps the exact same MIDI, audio, chart, and gameplay crates while replacing Bevy with direct `wgpu` + `winit` + `gilrs` + `glyphon`/`lyon`. *Honest tradeoff:* dramatically faster clean compiles (~20–30 s vs several minutes) and **zero Bevy ECS version churn**, at the cost of hand-writing ~300–500 lines of custom HDR Bloom passes, SDF vector pipeline, text/HUD layout, and input glue before M4.
- **USB MIDI Library & Backend:**
  - **`midir`** (`MIT`), using the default **WinMM** backend on Windows 11 (with opt-in `winrt` / `winmidi2` features available as Windows MIDI Services matures).
  - **Callback timestamping & burst safety:** `midir`'s native WinMM callback thread immediately stamps every arriving packet with `std::time::Instant::now()` (backed by Windows `QueryPerformanceCounter`) and pushes a compact `Copy` `RawMidiMessage` struct into a lock-free SPSC queue (`rtrb`, `MIT OR Apache-2.0`) or bounded `crossbeam-channel`. Typical arrival-to-queue latency is **<1–2 ms** (<5 ms p95), safely handling simultaneous multi-pad + CC4 bursts without allocation or locking.
  - **Hot-plug recovery:** `midir` lacks native WinMM hot-plug callbacks on Windows. A lightweight background watcher re-queries `midi_in.ports()` at ~1 Hz (or hooks Win32 `WM_DEVICECHANGE` / `nusb`), explicitly drops/closes stale WinMM handles on USB yank, and automatically reconnects whenever a port matching `"TD-07"` reappears.
- **Audio Playback, Codecs, Resampling, & Pitch-Preserving Slow-Down:**
  - **Output & WASAPI selection:** **`cpal`** (**`Apache-2.0`**—MIT-compatible; requires Apache-2.0 notice on redistribution) on its default Windows **WASAPI** shared-mode backend. `host.output_devices()` enumerates endpoints and persists the chosen TD-07KV stable device ID (`Device::id()` / friendly name fallback).
  - **Codec decoding & resampling:** **`symphonia`** (`MPL-2.0` weak-copyleft, pure Rust) with `wav`, `mp3`, `ogg`, and `flac` features enabled—zero OS codec dependencies (works identically even on Windows 11 N editions). Paired with **`rubato`** (`MIT OR Apache-2.0`) to resample decoded PCM cleanly to the WASAPI endpoint's native sample rate on song load.
  - **Pitch-preserving slow-down (`Signalsmith Stretch`, `MIT`):** Three Rust integration choices with distinct dev-toolchain tradeoffs:
    1. **`ssstretch`** (`MIT`, uses `cxx` + `cc`) — requires **MSVC only** on Windows dev machines (no LLVM/`libclang`), recommended starting point.
    2. **`signalsmith-stretch`** (`MIT`, uses `bindgen` + `cc`) — requires **both MSVC and LLVM/`libclang`** on dev machines.
    3. **Custom thin `cxx` bridge or emerging pure-Rust ports** (e.g., openDAW-style pure-Rust ports with zero C++ toolchain, though less battle-tested).
    - *M4 verification requirement:* Verify during the M4 audio prototype that the chosen crate exposes `inputLatency()`, `outputLatency()`, and `reset()`/`seek()` cleanly; if a community crate omits any of those methods, a ~50-line direct `cxx` shim over upstream C++11 `signalsmith-stretch.h` guarantees full API access.
  - **Playhead & pre-roll:** Runs the pre-decoded resampled PCM buffer through `Signalsmith Stretch` using the exact rate-aware latency formula in Section 1, with negative pre-roll (`t < 0`) driven by QPC before releasing the audio cursor at `t = 0`.
- **Vector Arcade 2D Rendering & Bloom:**
  - Bevy `Camera2d` with the standalone **`Hdr`** marker component (replacing the older `Camera { hdr: true }` field), built-in multi-pass **`Bloom`**, and **`Tonemapping::AcesFitted`** over DX12 flip-model fullscreen.
  - **Crisp antialiased vectors + HDR Bloom:** Hardware MSAA conflicts with HDR post-processing buffers in `wgpu`/Bevy. Pairing `Msaa::Off` with **`bevy_vector_shapes`** (`MIT OR Apache-2.0`, matched to the pinned Bevy minor version, e.g., `0.13+`/`0.14` for Bevy `0.19`) renders **analytic SDF anti-aliased** neon lines, capsules, polygons, and circles that stay razor-sharp at 4K, alongside additive particle quads for explosions and ground damage.
- **Windows 11 Packaging & Cross-Platform Path:**
  - `cargo build --release` builds a compact portable folder (`bachsmith.exe` + `assets/`, ~15–30 MB), or a single self-contained `.exe` if static vector fonts/shaders are embedded via `include_bytes!`.
  - **CRT hygiene:** Statically linking C++ (`Signalsmith Stretch`) via MSVC requires `-C target-feature=+crt-static` (or ensuring the standard Microsoft VC++ Redistributable is present on the living-room PC).
  - **Cross-platform later:** Essentially free. `wgpu` (Vulkan/Metal), `cpal` (CoreAudio/ALSA), `midir` (CoreMIDI/ALSA), `symphonia`, `rubato`, and `signalsmith-stretch` all target Windows, macOS, and Linux natively.
- **Multi-Agent AI Parallel Development Ergonomics:**
  - **Cargo workspace crates** (`bachsmith-core`, `bachsmith-chart`, `bachsmith-midi`, `bachsmith-audio`, `bachsmith-app`) enforce strict module boundaries at compile time. Rust's borrow checker and exhaustive `enum` matching catch parallel-agent integration mistakes before runtime, and `cargo test` runs pure-logic/replay tests headlessly in seconds.
- **Known Risks & Honest Weaknesses:**
  - **Bevy API churn:** Bevy changes ECS/rendering APIs across minor releases (e.g., `Camera { hdr: true }` → standalone `Hdr` component), which can trip up LLMs unless the exact Bevy version and canonical patterns are pinned in `docs/` (or mitigated by picking Option A-Lite).
  - **Compile times:** Initial clean builds of Bevy + `wgpu` take several minutes; mitigated by splitting non-Bevy crates into a Cargo workspace and using `lld` / dynamic linking in dev builds (2–5 s incremental rebuilds).
  - **C++ build tool needed on dev machines:** Wrapping C++11 `signalsmith-stretch` via `ssstretch`/`cxx` requires MSVC Build Tools installed on Windows dev machines (not needed by end users when built with `+crt-static`).

---

### Option B: C# / .NET 10 LTS Native Stack (`C# .NET 10 + MonoGame + DryWetMidi + NAudio + Signalsmith Stretch / SoundTouch.Net`)

A high-productivity managed native stack with fast compile-test cycles, deep LLM fluency, and mature Windows audio/MIDI libraries.

- **Language & Runtime / Engine:**
  - **C# on .NET 10 LTS** (`MIT`, supported through November 2028; avoids End-of-Support `.NET 8`, which reached EOS in November 2026) + **MonoGame `3.8.4+` / `3.8.5+`** (`Ms-PL`—permissive for MIT app code when consumed unmodified via NuGet).
- **USB MIDI Library & Backend:**
  - **`Melanchall.DryWetMidi`** (`MIT`), backed by native **WinMM** on Windows 11.
  - **Callback timestamping & burst safety:** Subscribes to `InputDevice.EventReceived` on the WinMM callback thread, immediately records `Stopwatch.GetTimestamp()` (Windows QPC), and enqueues value-type `struct RawMidiHit` records into a lock-free `Channel<RawMidiHit>` or pre-allocated ring buffer (zero heap allocations per hit). Arrival-to-event latency is **<2–4 ms** (<8 ms p95).
  - **Hot-plug recovery:** **Note:** `DryWetMidi`'s `DevicesWatcher` is **macOS-only** and does **not** work on Windows. On Windows 11, hot-plug recovery uses the same mechanism as Options A and C: ~1 Hz WinMM port-list polling or a Win32 `WM_DEVICECHANGE` window message hook, explicitly disposing/closing the stale `InputDevice` handle on disconnect before reopening `"TD-07"`.
- **Audio Playback, Codecs, Resampling, & Pitch-Preserving Slow-Down:**
  - **Output & WASAPI selection:** **`NAudio`** (`NAudio.Wasapi`, `MIT`) using `MMDeviceEnumerator` + `WasapiOut` (shared mode, event-driven callback, persisted WASAPI endpoint ID for the TD-07KV).
  - **Codec decoding & resampling:** Pre-decode songs to in-memory `f32` PCM on song load at the WASAPI device's native sample rate:
    - Windows 11's **`MediaFoundationReader`** decodes **MP3, WAV, FLAC, and AAC/M4A**, paired with **`MediaFoundationResampler`** to match the WASAPI endpoint rate (typically 48 kHz). *(Caveat: Windows 11 "N" editions require the Windows Media Feature Pack unless paired with pure-managed decoders.)*
    - **`NVorbis` + `NAudio.Vorbis`** (`MIT`, pure C#) decodes **OGG**, paired with **`WdlResamplingSampleProvider`** (built into NAudio) so 44.1 kHz OGG tracks match 48 kHz WASAPI endpoints cleanly.
    - Pre-decoding into memory also eliminates `MediaFoundationReader` COM apartment/seek quirks during playback and replay.
  - **Pitch-preserving slow-down (two viable sub-options):**
    1. **Recommended for quality & pure MIT:** Bundle a tiny (~100 KB) C-ABI wrapper DLL around **Signalsmith Stretch (`MIT`)** invoked via `[LibraryImport]` P/Invoke inside a custom NAudio `ISampleProvider`. Preserves strict MIT licensing end-to-end and delivers superior polyphonic concert-band fidelity.
    2. **Zero-C++ pure C# alternative:** **`SoundTouch.Net` + `SoundTouch.Net.NAudioSupport`** (`LGPL-2.1`). Drops straight into NAudio's `ISampleProvider` chain with zero native compilation, **but** requires deploying as separate dynamically linked DLLs (not IL-merged/single-file) to honor LGPL-2.1, and uses WSOLA time-stretching which can sound slightly softer on sustained band winds at 0.5x–0.7x.
  - **Playhead & pre-roll:** Custom `ISampleProvider` reads from the pre-decoded PCM buffer, applies the exact rate-aware latency formula from Section 1, and publishes `(song_time_s, qpc, rate, playing, seek_epoch)` snapshots; pre-roll (`t < 0`) runs on `Stopwatch` until `t = 0`.
- **Vector Arcade 2D Rendering & Bloom:**
  - Render crisp Vector Arcade geometry via custom **HLSL shaders** (analytic SDF shapes/lines drawn as instanced quads) into floating-point HDR `RenderTarget2D` (`SurfaceFormat.Vector4` / `HalfVector4`), followed by a custom 4–6 pass Kawase/Gaussian **HDR Bloom** + tonemapping shader and additive particle sprites.
  - **WindowsDX Swap-Chain Tradeoff (Important):** `MonoGame.Framework.WindowsDX` sits on the archived **SharpDX** DX11 wrapper and defaults to legacy **`SwapEffect.Discard`** (bitblt presentation) rather than modern DXGI flip-model fullscreen (`DXGI_SWAP_EFFECT_FLIP_DISCARD`). On Windows 11 DWM + living-room TVs, legacy bitblt can add an extra frame of compositor latency or less predictable VSync pacing compared to native DX12/Vulkan flip-model. MonoGame's newer native Vulkan backend (**`DesktopVK`** in `3.8.5+`) is the emerging path off SharpDX and toward cross-platform presentation, though less mature than `WindowsDX`.
  - **GC hitch prevention:** Manageable with strict discipline—use `struct` pools for aliens, lasers, particles, and MIDI hits, avoid LINQ/closures in `Update`/`Draw`, and run `GCSettings.LatencyMode = GCLatencyMode.SustainedLowLatency` during active songs.
- **Windows 11 Packaging & Cross-Platform Path:**
  - `dotnet publish -c Release -r win-x64 --self-contained` builds a self-contained app folder (~60–80 MB) that runs on any Windows 11 PC with zero .NET runtime installation required. *(Keep DLLs separate—not single-file bundled—if using LGPL `SoundTouch.Net`.)*
  - **Cross-platform later:** Moderate refactor cost. Requires moving to `DesktopGL` / `DesktopVK` and replacing Windows-only `NAudio.Wasapi` / `MediaFoundationReader` behind an `IAudioClock` interface (e.g., `miniaudio` P/Invoke).
- **Multi-Agent AI Parallel Development Ergonomics:**
  - **Fastest build/test loop (~1–2 s).** C# + .NET 10 + MonoGame has massive LLM familiarity, crisp `interface` boundaries across multi-project `.sln` libraries, trivial headless `xUnit` testing, and zero borrow-checker friction.
- **Known Risks & Honest Weaknesses:**
  - **Archived SharpDX & legacy swap chain:** `WindowsDX` relies on archived SharpDX + legacy `SwapEffect.Discard` bitblt unless adopting the newer `DesktopVK` target.
  - **Manual graphics/bloom boilerplate + MGCB step:** Unlike Bevy, HDR bloom, tonemapping, and SDF vector rendering must be authored in HLSL and compiled through MonoGame's `mgfxc` / MGCB shader pipeline (adding minor build-tool setup friction for headless AI agents).
  - **GC stutter risk if discipline slips:** Any accidental per-frame allocation in an agent's visual-polish PR can cause a Gen-2 GC spike on a 4K TV unless guarded by allocation checks.
  - **Windows coupling:** `NAudio.Wasapi` and `MediaFoundationReader` are Windows-only; cross-platform desktop later requires implementing a second audio backend.

---

### Option C: C++20 Minimal Native Stack (`C++20 + SDL3 (SDL_GPU) + RtMidi + miniaudio + Signalsmith Stretch`)

An ultra-lean, zero-GC, 100% permissive native C/C++ stack where every audio, MIDI, resampling, and time-stretch dependency drops in natively with zero FFI wrappers and zero copyleft licenses.

- **Language & Runtime / Engine:**
  - **C++20** (MSVC / Clang-cl via CMake + Ninja) + **SDL3** (stable `3.2+`, `zlib` license) using its modern **`SDL_GPU`** graphics abstraction (native **Direct3D 12** flip-model on Windows 11, Vulkan/Metal cross-platform).
- **USB MIDI Library & Backend:**
  - **`RtMidi`** (`MIT`-style license), default **WinMM** backend on Windows 11 (`RTMIDI_API_WINMM`).
  - **Callback timestamping & burst safety:** `RtMidiIn::setCallback()` executes on the WinMM callback thread; stamp with `std::chrono::steady_clock` (Windows QPC) and push fixed-size `RawMidiHit` POD structs into a lock-free SPSC ring buffer (e.g., `readerwriterqueue`, `BSD-2-Clause`). Latency **<1–2 ms** median, zero allocations.
  - **Hot-plug recovery:** ~1 Hz port-enumeration watcher or Win32 `WM_DEVICECHANGE` window hook from SDL3's event loop, explicitly closing stale WinMM handles before reopening `"TD-07"`.
- **Audio Playback, Codecs, Resampling, & Pitch-Preserving Slow-Down:**
  - **Output + WASAPI + Codecs + Built-in Resampling:** **`miniaudio`** (`MIT-0 / Public Domain`, single C header). Explicitly targets `ma_backend_wasapi`, enumerates playback endpoints via `ma_context_get_devices()`, binds directly to the persisted TD-07KV `ma_device_id`, includes built-in decoders for **MP3, WAV, and FLAC** (plus single-header `stb_vorbis` [Public Domain] for **OGG**), **and natively resamples decoded audio to the target WASAPI device's sample rate** inside `ma_decoder` with zero extra libraries.
  - **Pitch-preserving slow-down:** **`Signalsmith Stretch`** (`MIT`, single C++11 header) drops directly into C++ with zero FFI glue.
  - **Playhead & pre-roll:** Pre-decode and resample via `ma_decoder` to an in-memory `f32` buffer on song load, feed `Signalsmith Stretch::process(...)` inside `miniaudio`'s WASAPI `dataCallback`, and compute `song_time_s` via the exact rate-aware latency formula in Section 1.
- **Vector Arcade 2D Rendering & Bloom:**
  - **`SDL_GPU`** (DX12 on Windows 11) gives direct access to HDR floating-point render targets (`SDL_GPU_TEXTUREFORMAT_R16G16B16A16_FLOAT`), DXGI flip-model presentation, instanced SDF vector shaders, multi-pass HDR bloom, and additive GPU particles with zero GC and minimal binary footprint.
  - **Shader compilation (Windows-11-first hygiene):** Avoid **`SDL_shadercross`** for v1—it currently lacks stable release tags and pulls heavy `DXC` + `SPIRV-Cross` build dependencies. On Windows 11, compile HLSL → DXIL directly using the Windows SDK's **`dxc.exe`** in CMake, deferring cross-platform SPIR-V/MSL shader cross-compilation until macOS/Linux support is prioritized.
  - Text/UI requires pairing with `SDL_ttf` (`zlib`) or a lightweight custom vector-font renderer (which fits the Vector Arcade aesthetic well).
- **Windows 11 Packaging & Cross-Platform Path:**
  - Compiles to a tiny single-folder bundle (`bachsmith.exe` + `SDL3.dll` + `assets/`, <10 MB total; statically link CRT with `/MT` or bundle VC++ runtime), instant cold start.
  - **Cross-platform later:** Native across Windows, macOS, and Linux (`SDL_GPU` DX12/Metal/Vulkan, `miniaudio` WASAPI/CoreAudio/ALSA, `RtMidi` WinMM/CoreMIDI/ALSA), once shaders are also compiled to SPIR-V/MSL.
- **Multi-Agent AI Parallel Development Ergonomics:**
  - Clean CMake targets and Catch2 / GoogleTest headless tests work well for pure logic, **but** C++20 is materially harder for parallel AI swarming than Rust or C#: header/include coupling, MSVC/CMake dependency setup, shader build plumbing, and higher risk of subtle UB/dangling-pointer/data-race bugs across concurrent audio/MIDI/render threads.
- **Known Risks & Honest Weaknesses:**
  - **Highest boilerplate before M4:** You build your own 2D vector renderer, HDR bloom pipeline, text/HUD layout, and JSON/config plumbing (e.g., `nlohmann/json`, `MIT`).
  - **Memory & thread safety burden:** No borrow checker or managed runtime; concurrent MIDI + audio + render code requires strict review discipline.

---

### 2.4 Evaluated & Excluded for v1

To keep the decision focused on genuinely viable options, these popular stacks were evaluated and ruled out against the locked constraints:

| Excluded Option | Primary Technical Reason for Exclusion |
| --- | --- |
| **Bare Browser / WebMIDI + WebAudio** | WebMIDI permissions/hot-plug friction, browser audio sandbox lacks reliable WASAPI device routing to TD-07KV, Chromium compositor jitter, and weak offline local folder auto-discovery (`songs/`). |
| **Tauri v2 (Rust Audio/MIDI Core) + WebView2/WebGL2** | Keeps MIDI/audio native, **but** introduces unnecessary dual-stack/dual-language complexity (Rust + TypeScript/Vite + IPC serialization for 60–120 Hz render state), awkward WebView2 exclusive/TV fullscreen and focus/gamepad control, and Chromium compositor indirection—all extra friction for zero benefit on a living-room Vector Arcade screen. |
| **Godot 4 (GDScript or C#)** | Built-in MIDI is frame-polled rather than callback-timestamped, and Godot lacks native pitch-preserving time-stretching; bypassing both its MIDI and audio subsystems via external C# libraries fights the engine while adding scene-file merge friction for parallel AI agents. |
| **Python + Pygame / Arcade** | `pygame.mixer` lacks WASAPI device selection and real-time pitch-preserving slow-down; Python's GIL and GC cause timing jitter on callback-heavy MIDI bursts and 4K 60+ fps HDR bloom rendering. *(Python remains ideal for offline `tools/` charting!)* |

---

## 3. Side-by-Side Comparison Matrix

| Criterion | Option A: Rust + Bevy *(or A-Lite `wgpu`)* | Option B: C# (.NET 10 LTS) + MonoGame | Option C: C++20 + SDL3 (`SDL_GPU`) |
| --- | --- | --- | --- |
| **MIDI Latency & Burst Safety** | **Excellent** (`midir` WinMM callback + QPC + `rtrb`, <1–2 ms) | **Excellent** (`DryWetMidi` WinMM callback + QPC + struct queue, <2–4 ms) | **Excellent** (`RtMidi` WinMM callback + QPC + SPSC queue, <1–2 ms) |
| **Win11 TD-07KV Hot-Plug Recovery** | **Parity** (~1 Hz poll or Win32 `WM_DEVICECHANGE` + clean handle teardown) | **Parity** (`DevicesWatcher` is macOS-only; uses ~1 Hz poll or `WM_DEVICECHANGE` on Win11) | **Parity** (~1 Hz poll or Win32 `WM_DEVICECHANGE` + clean handle teardown) |
| **WASAPI Output Selection** | **Excellent** (`cpal` shared-mode + device ID) | **Excellent** (`NAudio.Wasapi` `MMDeviceEnumerator`) | **Excellent** (`miniaudio` `ma_backend_wasapi`) |
| **Codecs & Sample-Rate Resampling** | **Excellent** (`symphonia` MP3/WAV/OGG/FLAC + `rubato`, OS-independent) | **Very Good** (Win11 `MediaFoundationReader`/`Resampler` + `NVorbis` + `WdlResampler`; Win11 N caveat) | **Best** (`miniaudio` built-in MP3/WAV/FLAC + `stb_vorbis` + native built-in resampler) |
| **Pitch-Preserving Slow-Down (0.5x–1.0x)** | **Excellent** (`Signalsmith Stretch` MIT via `ssstretch`/`cxx`; verify full API in M4) | **Very Good** (`Signalsmith Stretch` P/Invoke DLL [MIT] or `SoundTouch.Net` [LGPL-2.1]) | **Excellent** (`Signalsmith Stretch` MIT header-only, zero glue) |
| **Vector Arcade HDR Bloom & Flip-Model** | **Best out-of-box** (Bevy `Camera2d` + `Hdr` + `Bloom` + `bevy_vector_shapes` SDF AA, DX12 flip-model; *A-Lite: manual ~300–500 LOC*) | **Good with caveat** (Custom HLSL SDF/Bloom; `WindowsDX` uses archived SharpDX + legacy `SwapEffect.Discard` bitblt unless using newer `DesktopVK`) | **Very Good** (`SDL_GPU` DX12 flip-model HDR + custom HLSL/DXIL via `dxc.exe`, most boilerplate) |
| **60+ fps Frame Pacing / GC Risk** | **Zero GC** (deterministic native) | **Low risk with discipline** (requires zero-alloc hot loop & pooling) | **Zero GC** (deterministic native) |
| **Windows 11 Packaging** | **Best** (portable `exe` + `assets/` ~15–30 MB, or embedded single `.exe`; `+crt-static` for C++ CRT) | **Good** (self-contained `.NET 10` folder ~60–80 MB; separate DLLs if LGPL) | **Best** (`exe` + `SDL3.dll` + `assets/`, <10 MB; `/MT` or VC++ runtime) |
| **Cross-Platform Path Later** | **Free** (DX12/Vulkan/Metal, `cpal`, `midir`, `symphonia`) | **Moderate rewrite** (swap to `DesktopGL`/`DesktopVK` & replace `NAudio` backend) | **Good** (native C++ portability; add SPIR-V/MSL shader compile later) |
| **License Compatibility (MIT Repo)** | **Clean** (MIT / Apache-2.0 [`cpal`] / MPL-2.0 [`symphonia`]) | **Clean with care** (MIT / Ms-PL; LGPL-2.1 dynamic link if using SoundTouch) | **Purest** (100% MIT / MIT-0 / zlib / Public Domain) |
| **AI Swarming Ergonomics** | **Strong** (compiler & Cargo workspaces prevent integration bugs; watch Bevy churn or use A-Lite) | **Fastest iteration** (~1–2 s builds, highest LLM fluency; watch MGCB & GC) | **Hardest** (CMake/MSVC/shader friction + manual memory/thread safety) |

---

## 4. System & Module Boundaries

Regardless of which option is chosen, Bachsmith enforces strict module boundaries so M1 (MIDI), M2 (Charting), M3 (Chart Format), M4 (Gameplay), M5 (Vector Arcade Visuals), M6 (Song Import), and M7 (Calibration) can execute in parallel against stable interfaces:

```mermaid
flowchart LR
    subgraph Offline["tools/ (Out-of-Band Prep - Python / OMR / Alignment)"]
        T1["Sheet Scan + Audio"] --> T2["Offline Charting and Timing Alignment"]
    end

    subgraph Library["songs/piece/ (Local Gitignored Data Contract)"]
        S1["chart.json + audio (.mp3/.wav/.ogg/.flac)"]
        S2["chart.overrides.json (proposed M3/M6 seam)"]
    end

    subgraph Assets["assets/ (Committed Game Art and Fonts)"]
        A1["Vector Fonts / Shaders / UI SFX"]
    end

    subgraph Runtime["src/ (Zero-Cost 100% Local Live Game Runtime)"]
        direction TB
        M1["midi_input (WinMM Callback Thread + QPC + Hot-Plug)"]
        M2["audio_clock (WASAPI + Pre-Decode/Resample + Stretch + Pre-Roll)"]
        M3["chart_loader (Auto-Discover songs/ + Validate + Overrides)"]
        M4["gameplay_core (Pure Headless Logic - Pad Map, Wall-Clock Hit Windows, Scoring, Calibration)"]
        M5["vector_renderer and tv_ui (60+ fps HDR Bloom, SDF Vectors, Virtual 1080p Canvas, Hands-Free UI)"]

        M1 -->|"Lock-free RawMidiEvent queue"| M4
        M2 -->|"Atomic AudioClockSnapshot (time_s, qpc, rate, playing, seek_epoch)"| M4
        M2 -->|"Interpolated song_time_s + visual_offset"| M5
        M3 -->|"Validated SongChart"| M4
        M4 -->|"RenderSnapshot and Blast/Damage Events"| M5
    end

    T2 -->|"Writes files only (zero live coupling)"| S1
    S1 --> M3
    S2 --> M3
    M3 -.->|"Optional in-app +/-10 ms nudge (proposed M3/M6)"| S2
    A1 --> M5
    M2 -->|"Backing Track Only (WASAPI Shared)"| HW1["Roland TD-07KV (USB Audio / Aux to Headphones)"]
    HW2["Roland TD-07KV (USB MIDI Out)"] --> M1
```

### Master Clock & Wall-Clock Slow-Down Semantics

To keep slow-down practice (0.5x–1.0x) intuitive and calibration consistent across all speeds:

- **Snapshot contract:** `audio_clock` publishes an atomic/triple-buffered `AudioClockSnapshot { song_time_s, qpc_instant, playback_rate, playing, seek_epoch }`. Gameplay discards/re-anchors hit comparisons whenever `playing == false` or `seek_epoch` changes, preventing misjudged hits across pause/seek transitions.
- **Physical wall-clock invariants:** The following timing parameters remain anchored to **physical wall-clock seconds** (not scaled by `playback_rate`):
  - **M7 split calibration offsets:** TV HDMI display lag (~30–120 ms) and USB Audio path lag (~15–40 ms) are hardware delays independent of song tempo.
  - **Hit timing windows:** Tiered scoring within **±300 ms** and the **~750 ms** catch cutoff represent human rhythmic reaction time in real seconds; slowing a song to 0.5x gives the drummer twice the physical time between consecutive notes without artificially inflating the hit window to ±600 ms / 1.5 s.
  - **Alien descent lookahead (~1 s default):** Aliens always spend ~1.0 wall-clock second descending from spawn to the blaster line, so descent speed stays visually calm and readable at every practice tempo.

### Windows 11 Living-Room TV & TD-07KV Hygiene

All three stacks must enforce three Windows 11 environment details from M1/M4 onward:

1. **TD-07KV USB Mode (`VENDOR` vs `GENERIC`):** In M1 setup docs, check the module's USB driver mode. `VENDOR` mode (using Roland's free Windows driver) carries **both USB MIDI and USB Audio** over one USB cable; `GENERIC` mode is class-compliant USB MIDI only (requiring a 3.5 mm aux cable for backing track audio).
2. **4K TV Windows DPI Scaling (200%–300%):** Declare Per-Monitor v2 DPI awareness and render all gameplay/HUD layouts in a fixed **1920×1080 virtual logical coordinate canvas** scaled crisply to the physical TV backbuffer, so 10-foot typography and blaster column geometry look identical on 1080p and 4K living-room TVs.
3. **WinMM USB Unplug / Reopen Teardown:** When a USB cable is bumped or the TD-07KV is power-cycled, explicitly stop, reset, and close (`midiInStop` / `midiInReset` / `midiInClose`) the stale WinMM handle before attempting port reopen so Windows does not leak or wedge the port.

### Repository & Contract Boundaries

| Directory / Module | Responsibility | Strict Boundary Rule |
| --- | --- | --- |
| **`tools/`** | Out-of-band Python/CLI charting scripts, OMR/MusicXML alignment, MIDI capture/replay utilities. | Never imported or invoked by `src/` at runtime. Communicates with `src/` **only** by writing files into `songs/<piece>/`. |
| **`songs/`** | Local gitignored song folders (`songs/<piece>/chart.json`, relative audio file, optional `chart.overrides.json` *proposed in M3/M6*). | Auto-discovered by `src/` on startup/refresh. Never committed to git (except `songs/README.md`). |
| **`assets/`** | Committed MIT-safe shaders, vector fonts, icons, and optional UI feedback SFX. | Zero copyrighted song audio or scans. |
| **`src/chart`** | Parses & validates `chart.json` (and merges optional overrides if adopted in M3/M6). | Pure data layer; zero audio/GPU dependencies. |
| **`src/midi`** | Dedicated native WinMM callback thread, QPC timestamping, crosstalk debounce, raw note/velocity/CC4 retention, `"TD-07"` auto-detect + hot-plug recovery with handle teardown, plus deterministic replay of recorded MIDI logs for headless testing. | Exposes a trait/interface yielding `MidiHitEvent` values; never touches rendering or audio threads. |
| **`src/audio`** | WASAPI shared-mode device enumeration/selection, pre-decoded & resampled `f32` PCM loading (MP3/WAV/OGG/FLAC), pitch-preserving slow-down (0.5x–1.0x), negative pre-roll (`t < 0`), seek, and atomic `AudioClockSnapshot`. | Owns the master musical clock; exposes a clean `AudioEngine` interface mockable in tests. |
| **`src/gameplay`** | Pure, deterministic game logic: configurable pad-to-lane mapping (with easy-mode boolean hi-hat), split wall-clock calibration offsets, nearest-unmatched-note hit judgment (±300 ms scored, ~750 ms catch cutoff), no-fail progress scoring, alien timeline state. | **100% headless & unit-testable** without a GPU, audio device, or drum kit. |
| **`src/render`** | Vector Arcade renderer (antialiased SDF/vector aliens, blasters, laser blasts, gentle miss damage, HDR bloom, additive particles on a DPI-aware virtual 1080p canvas) + 10-foot TV UI with hands-free drum/keyboard/gamepad navigation. | Read-only consumer of `gameplay` state + interpolated visual song time; never performs hit-judgment math. |

---

## 5. Recommendation (Non-Binding)

> **This is a recommendation only.** Per [AGENTS.md](../AGENTS.md) and [roadmap.md](roadmap.md), the choice belongs exclusively to the project owner. No implementation work in `src/` will start until the chosen stack is recorded in [decisions.md](decisions.md).

### Primary Recommendation: **Option A — Rust Native Stack (`Rust + Bevy + midir + cpal/Symphonia/Rubato + Signalsmith Stretch`)**

Why Option A is the strongest fit for Bachsmith's specific constraints:

1. **Fastest path to genuine Vector Arcade beauty on a 4K TV:** Bevy provides native DX12 flip-model presentation, `Camera2d` + `Hdr` + multi-pass `Bloom`, tonemapping, and SDF antialiased vectors (`bevy_vector_shapes`) out of the box—eliminating hand-rolled bloom pipelines and avoiding MonoGame `WindowsDX`'s archived SharpDX / legacy `SwapEffect.Discard` bitblt tradeoff. *(If you want Rust's zero-GC audio/MIDI safety with faster compiles and zero Bevy version churn, **Option A-Lite** using direct `wgpu` + `winit` is a clean drop-in variant sharing the exact same core crates.)*
2. **Zero-GC rhythm determinism + portable living-room ergonomics:** Impossible to introduce surprise GC stutters during dense 16th-note passages, and deploys as a clean portable folder (or single embedded `.exe`) with sub-second startup.
3. **OS-independent audio + clean licensing:** Pure-Rust `symphonia` (MP3/WAV/OGG/FLAC) + `rubato` resampling + `cpal` (`Apache-2.0`) + MIT `Signalsmith Stretch` (`ssstretch`/`cxx`) gives high-fidelity slow-down on concert band recordings with zero GPL/LGPL dynamic-linking constraints and zero Windows "N" codec dependencies.
4. **Built for multi-agent parallel swarming:** Cargo workspace crates and Rust's type system catch interface drift between parallel M1/M3/M4/M5 agents at compile time, while cross-platform desktop (macOS/Linux) stays free for the future.

*Required discipline if Option A is chosen:* Pin an exact current Bevy release (e.g., `0.18` or `0.19`) + matching `bevy_vector_shapes` on day one, disable `bevy_audio` completely, verify `Signalsmith Stretch` latency/seek bindings early in M4, and commit a short Bevy conventions cheat sheet in `docs/` so parallel AI agents never mix APIs across Bevy versions.

### Strong Runner-Up: **Option B — C# / .NET 10 LTS Native Stack (`MonoGame + DryWetMidi + NAudio + Signalsmith Stretch P/Invoke`)**

Pick **Option B** instead if you prioritize:
- **Fastest edit-compile-test loop (~1–2 s)** and maximum AI familiarity without Rust's borrow checker or Bevy version churn;
- **Windows-11-first C# ecosystem pragmatism** over free cross-platform audio portability—and you are comfortable authoring custom HLSL bloom/SDF shaders via MonoGame's MGCB pipeline, enforcing zero-allocation pooling during gameplay, and accepting either `WindowsDX`'s legacy SharpDX swap-chain behavior or evaluating MonoGame's newer `DesktopVK` target.

### Next Step (Owner Gate)

Once the project owner selects **Option A** (Bevy or A-Lite `wgpu`), **Option B**, **Option C** (or requests adjustments), we will:
1. Record the dated decision in [docs/decisions.md](decisions.md).
2. Draft the shared M3 chart format & module interface specs.
3. Kick off parallel M1 (MIDI input spike), M2 (Charting spike), and early M5 (Vector Arcade visual prototype).
