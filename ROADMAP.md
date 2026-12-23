# Roadmap

RUSTATION is built in milestones. A milestone is done when its exit criteria are met, not when a date arrives. Thresholds marked `TODO` are set after the first baseline exists; they are not guessed. The detailed planning documents are in Indonesian: [docs/plan/roadmap.md](docs/plan/roadmap.md).

## Where we are

- **The v0.1 code is complete (2026-12-24); nothing is released yet.** Every feature planned for v0.1 is built, and more than planned. What is left before the release are checks by people and the release steps, listed under v0.1 below.
- **v0.1 is the whole pipeline, up to colorization.** The first release is an application (CLI and desktop app) that takes raw flight files to a corrected, colored LAS. It is built in the internal steps listed under v0.1, each one measured against the result of the step before it.
- This is a new design, not a port. An earlier Python prototype exists outside this repository; it is prior art and a source of lessons, nothing more. There is no parity target, no golden files from it, and no promise to carry its features over. A feature enters this project only through a milestone below.
- Ground truth is external: CloudStation output on the same flights, survey control points (GCP), and the sensor vendor's documented formats.
- RTKLIB is not ours. It is wrapped as the PPK engine instead of being rewritten ([ADR-002](docs/adr/ADR-002-rtklib.md)). Changing that needs the owner's approval.
- License: GPL-3.0 ([ADR-007](docs/adr/ADR-007-lisensi.md)). CI checks the licenses of the Rust dependencies and the package carries their notices.

## Milestones

### Stage 0 — Research and ADRs
ADRs for the strategy and what this design does differently from the prototype (ADR-000), language and Cargo workspace layout (ADR-001), RTKLIB integration, external process or FFI (ADR-002), LAS/LAZ library (ADR-003), linear algebra and numerics for the INS filter (ADR-004), GUI framework (ADR-005), validation against CloudStation and GCP (ADR-006), license (ADR-007), Windows distribution (ADR-008).

Exit criteria:
- [x] Each ADR above is accepted or explicitly deferred by the owner (2026-12-20).
- [x] ADR-000 lists the concrete differences from the prototype.
- [x] Test flights are chosen and stored in `data/` (outside git): one open-sky flight and one forest flight. `data/MANIFEST.md` holds the vendor reference values of the open-sky flight, from its reports; the owner decided on 2026-12-22 that these are enough and that the forest flight has none.
- [x] A spike reads one `.sbg` file in Rust and decodes its IMU samples ([results](docs/research/spike-sbg.md)).
- [x] RTKLIB decision recorded: external process (ADR-002).

### v0.1 — Full pipeline and app, up to colorization
From raw files to a corrected, colored LAS 1.4 (point format 7) or LAZ, through the `rustation` CLI and a desktop app. Built in this order; later steps are measured against the baseline of the earlier ones.

Built:
- [x] **1. Parsers and CLI.** `.sbg`, `.hesai`, `.ys`, `.profile` and `.camera`; device clock to GPST; the user's own LiDAR and camera calibration, from files or typed values; `rustation info`.
- [x] **2. First end-to-end slice.** Georeferencing with the real-time trajectory; LAS 1.4 and LAZ output in UTM WGS84.
- [x] **3. GNSS and PPK.** Rover RINEX from the flight, PPK through RTKLIB, SNR mask, `rustation ppk`.
- [x] **4. Own trajectory (SBET).** Loosely coupled INS filter with an RTS smoother, SBET and smrmsg output, PDF report.
- [x] **5. Strip adjustment and GCP.** With or without GCP, PDF report, reprocessing with stored corrections.
- [x] **6. Colorization.** From aerial photos or a GeoTIFF orthomosaic, 16-bit RGB.
- [x] **7. Desktop app and Windows package.** Projects, multi-flight import with resume, 3D view, timeline, Indonesian and English, zip package and user guide.
- [x] **8. Desktop app on par with the prototype.** Added by the owner on 2026-12-22. Steps and deliberate differences: [plan](docs/plan/gui-setara.md).

Added during v0.1:
- [x] Strip adjustment across overlapping flights, with one combined PDF and one per flight.
- [x] Two strip adjustment methods, Robust (default) and Precise.
- [x] Removal of isolated points.
- [x] All flights of a project together in the 3D view, and several flights exported as one file.
- [x] Windows installer with everything included.
- [x] "Run" in the colouring dialog processes every flight of the project that needs it.
- [x] Base observation file shared between flights of one project.
- [x] Warnings for a flight far from the others, in another UTM zone, or with a confusing name.
- [x] Project files (`.rstn`) that open with a double click.

Research questions to settle inside step 6, because they decide whether the geometry is right:
- [x] The photo trigger latency. Measured on both sample flights: 0.25 s, about ±0.02 s (the prototype used 0.42 s with the small angles ignored). See `docs/research/kamera.md`.
- [x] The meaning of the small boresight angles in `.camera`. Measured: they apply in the body frame with reversed sign.
- [ ] The unit of `time-offset` in `.camera` is not confirmed. The pipeline does not use it; the photo latency covers it.
- [x] Whether the photo↔EVENT_C pairing holds on flights other than the first one. It holds on both: one event more than photos, photo i = event i+1.

Exit criteria, met:
- [x] Every format decodes the two test flights without errors; counts and time spans match the file headers.
- [x] User-supplied LiDAR and camera calibration replaces the flight's files, changes the output as expected, and is recorded in every run report.
- [x] Unit and property-based tests and parser fuzzing run in CI without field data.
- [x] Parallel processing gives deterministic results.
- [x] The fix rate is measured on both flights and reported by `ppk` and `sbet`: 100 % of the epochs since `pos2-rejionno` is 5 m, from 99.5 % (open sky) and 97.2 % (forest) before ([RTKLIB results](docs/research/rtklib-verifikasi.md)). A fixed epoch is not proof of a correct position.
- [x] Strip adjustment improves the strip and GCP residuals. Open-sky flight, own trajectory, height RMSE between strips and against GCP: 0.145 m and 0.221 m before, 0.112 m and 0.045 m with Robust, 0.106 m and 0.018 m with Precise. The GCPs also set the height, so theirs is a spread, not an independent accuracy ([results](docs/research/validasi-gcp.md)).
- [x] A time and memory baseline is recorded: 7 GB flight, own trajectory, strip adjustment and photo colours in 39 min on a 64-thread PC, 1.8 GB peak memory.
- [x] Long jobs run off the UI thread (tested).

Exit criteria, open (these need a person):
- [ ] The LAS opens correctly in CloudStation and in Global Mapper.
- [ ] A surveyor runs the full path from raw files to a colored LAS in the app without errors or freezes.
- [ ] The colours are judged by eye on both flights, and one real orthomosaic is tried.
- [ ] The app is used on an ordinary PC with a weak GPU, and time and memory are noted.
- [ ] Keyboard use and a screen reader (NVDA or Narrator) are tried in the real window.
- [ ] The Precise method is tried on a corridor flight with a few long lines.
- [ ] The owner sets the accuracy thresholds from the measured baselines, or moves them to v0.2: fix rate, trajectory, strips, photo colour shift, time and memory.
- [ ] The owner decides whether the height bias of about 0.2 m without GCP blocks the release ([issue 32](https://github.com/ricoadtxx/rustation/issues/32)). Until it is explained, heights need a GCP.

Release:
- [ ] The installer and the zip package are tried on a clean Windows PC.
- [ ] The owner confirms the license check of the third-party components (Rust crates and RTKLIB).
- [ ] The version changes from `0.1.0-dev` to `0.1.0` and the "Unreleased" part of the changelog moves under it.
- [ ] The owner creates the tag `v0.1.0`, checks the draft release and publishes it.

### v0.2 — Colorization quality and speed
Refinements that v0.1 deliberately leaves out:
- [ ] Why photo colors look darker than CloudStation (brightness / white balance?).
- [ ] Occlusion (z-buffer), bilinear interpolation, blending between photos.
- [ ] Large orthomosaics read per window.
- [ ] Coloring speed: measure in v0.1, set a target (`TODO`).

Exit criteria:
- Open: color difference against CloudStation is measured before and after, and improves (`TODO`: threshold).
- Open: coloring time per flight meets the target set from the v0.1 measurement.

### v0.3 — Tightly coupled INS
The filter uses raw GNSS observations (pseudorange, carrier phase, Doppler) instead of a position solution, so it keeps working with few satellites. The aim is forest flights, where multipath makes PPK lose its fix. Hard SNR masking is compared with SNR-based weighting and innovation gating. The decision on how to get satellite and atmosphere models (reuse RTKLIB code or own) goes to ADR-004.

Exit criteria:
- Open: on the forest flight, in the segments where v0.1 loses its fix, the trajectory is closer to CloudStation than the v0.1 baseline (`TODO`: threshold).
- Open: on the open-sky flight it is not worse than the v0.1 baseline.
- Open: artificial GNSS gaps (satellites removed from the same data) are used as an extra test.

### v0.4+ — Ideas (not evaluated)
Basic ground classification before export. Team ideas: `TODO`. Each one needs an issue and, where it changes a decision above, an ADR.

## Not planned
- Feature parity with the Python prototype.
- Sensors or formats beyond the YellowScan Qube 640 and the Hesai XT32M2X, until there is an ADR and owner approval.
- Operating systems other than Windows in the first releases.

## Where a Rust developer can help

Open tasks will be GitHub issues labelled `help wanted`; the smaller ones will also be labelled `good first issue`. By area:

| Area | Crate | Examples |
|---|---|---|
| Formats | `parse` | sbgECom, Hesai and TLV `.ys` readers; property tests, parser fuzzing |
| GNSS | `gnss` | convbin / RTKLIB wrapper, UBX → RINEX, PPK configuration |
| Navigation | `ins` | INS filter, RTS smoother, SBET / smrmsg writer |
| Geometry | `geo` | Georeferencing, strip adjustment, CRS transforms |
| Output | `lasio` | LAS 1.4 / LAZ writer, point formats 6 and 7 |
| Colorization | `camera` | Camera pose, projection, windowed orthomosaic reads, occlusion |
| Application | `cli`, `gui` | CLI commands, GUI, background jobs |
| Validation | `validate` | Comparison and reports against CloudStation and GCP |
| Performance | all | Benchmark harness and a regression threshold (the project has none yet) |
| Packaging | `dist`, CI | Windows zip package, release workflow |

Work that touches the INS filter numerics, the time system (GPST), CRS handling or tolerances is reviewed with extra care: see [CONTRIBUTING.md](CONTRIBUTING.md).