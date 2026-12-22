# Roadmap

RUSTATION is built in milestones. A milestone is done when its exit criteria are met, not when a date arrives. Thresholds marked `TODO` are set after the first baseline exists; they are not guessed. The detailed planning documents are in Indonesian: [docs/plan/roadmap.md](docs/plan/roadmap.md).

## Where we are

- **v0.1 is in preparation; nothing is released yet.** The parsers, PPK through RTKLIB, the INS filter and smoother, georeferencing, strip adjustment with GCP, colouring from photos or an orthomosaic, the CLI and the desktop app are in the code. The Windows package and the user guide exist. The exit criteria below are still open.
- **v0.1 is the whole pipeline, up to colorization.** The first release is an application (CLI and desktop app) that takes raw flight files to a corrected, colored LAS. It is built in the internal steps listed under v0.1, each one measured against the result of the step before it.
- This is a new design, not a port. An earlier Python prototype exists outside this repository; it is prior art and a source of lessons, nothing more. There is no parity target, no golden files from it, and no promise to carry its features over. A feature enters this project only through a milestone below.
- Ground truth is external: CloudStation output on the same flights, survey control points (GCP), and the sensor vendor's documented formats.
- RTKLIB is not ours. It is wrapped as the PPK engine instead of being rewritten ([ADR-002](docs/adr/ADR-002-rtklib.md)). Changing that needs the owner's approval.
- License: GPL-3.0 ([ADR-007](docs/adr/ADR-007-lisensi.md)). Open before any public release: the license check of third-party components.

## Milestones

### Stage 0 — Research and ADRs
ADRs for the strategy and what this design does differently from the prototype (ADR-000), language and Cargo workspace layout (ADR-001), RTKLIB integration, external process or FFI (ADR-002), LAS/LAZ library (ADR-003), linear algebra and numerics for the INS filter (ADR-004), GUI framework (ADR-005), validation against CloudStation and GCP (ADR-006), license (ADR-007), Windows distribution (ADR-008).

Exit criteria:
- [x] Each ADR above is accepted or explicitly deferred by the owner (2026-12-20).
- [x] ADR-000 lists the concrete differences from the prototype.
- [ ] Test flights are chosen and stored in `data/` (outside git): at least one open-sky flight and one forest flight (multipath). `data/MANIFEST.md` lists each flight with its CloudStation reference values.
- [x] A spike reads one `.sbg` file in Rust and decodes its IMU samples ([results](docs/research/spike-sbg.md)).
- [x] RTKLIB decision recorded: external process (ADR-002).

### v0.1 — Full pipeline and app, up to colorization
From raw files to a corrected, colored LAS 1.4 (point format 7) or LAZ, through the `rustation` CLI and a desktop app. Built in this order; later steps are measured against the baseline of the earlier ones.

To do:
1. **Parsers and CLI.** `.sbg` (sbgECom frames, IMU_SHORT 200 Hz, real-time EKF, clock model → GPST), `.hesai` (YellowScan header, Hesai XT32M2X packets, triple return, near-range noise filter), `.ys` (TLV header with embedded sbgECom copy), `.profile` / `.camera` calibration files, read from the flight by default. A settings file (per project, overridable per flight) can replace them with the user's own LiDAR calibration (mounting, lever arm, per-beam boresight) and camera calibration (intrinsics, lever arm, boresight, `time-offset`), from files or typed values. `rustation info` prints a file summary and the calibration in use. Errors are typed; no `unwrap` on the data path.
2. **First end-to-end slice.** Georeferencing (mounting, lever arm, per-beam boresight) with the real-time EKF trajectory stored in the `.sbg` file, and LAS 1.4 PDRF 6 / LAZ output. Accuracy is limited on purpose; this is the baseline for every later step.
3. **GNSS and PPK.** GPS1_RAW → UBX RAWX/SFRBX → RINEX rover (convbin), PPK through RTKLIB, ephemeris from the rover when the base nav file is missing. Settings live in a versioned config file, including an SNR mask per frequency for rover and base (starting values from the prototype: L1 35 dB-Hz, L2/L5 unmasked; verify on the forest flight). The mask is skipped when the base RINEX has no SNR observations, so RTKLIB does not drop every satellite.
4. **Own trajectory (SBET).** Loosely coupled INS filter with an RTS smoother, SBET + smrmsg output, PDF report. The GNSS update step is kept modular so raw observations can be added in v0.3. State count and filter design are decided in ADR-004, not assumed.
5. **Strip adjustment and GCP.** Boresight, per-strip and drift corrections, iterative, PDF report; GCP height tie with automatic CRS detection; automatic reprocessing when corrections change.
6. **Colorization.** Photo time (EVENT_C → GPST plus latency), per-photo camera pose, point projection, most central photo per point, RGB in LAS point format 7 (16 bit), GeoTIFF orthomosaic option (files that fit in memory; the limit is documented).
7. **Desktop app and Windows package.** GUI per ADR-005: project home, multi-flight import with resume, survey/turn/transit line segmentation with per-line timeline, trajectory wizard (manual base coordinates, latitude/longitude sign check, datum choice), calibration settings (LiDAR and camera, from files or typed values), colorization source dialog (aerial photos or orthomosaic), progress overlay with locked UI, 3D view with color modes, installer or executable for non-developer users.
8. **Desktop app on par with the prototype.** Added by the owner on 2026-12-22: file and folder pickers, the flight path and its survey lines in 3D before processing, per-line time ranges, choosing which lines are processed, a strip adjustment dialog with results, loading an SBET, exporting to LAS/LAZ, showing the calibration files, and finding past flights. Steps and deliberate differences: [plan](docs/plan/gui-setara.md).

Research questions to settle inside step 6, because they decide whether the geometry is right:
- [x] The photo trigger latency. Measured on both sample flights: 0.25 s, about ±0.02 s (the prototype used 0.42 s with the small angles ignored). See `docs/research/kamera.md`.
- [ ] The meaning of the small boresight angles and `time-offset` in `.camera`. Measured: the small angles apply in the body frame with reversed sign. The unit of `time-offset` is not confirmed.
- [x] Whether the photo↔EVENT_C pairing holds on flights other than the first one. It holds on both: one event more than photos, photo i = event i+1.

Exit criteria:
- Met (2026-12-22, two flights): every format decodes the test flights without errors; counts and time spans match the file headers.
- Met: user-supplied LiDAR and camera calibration replaces the flight's files, changes the output as expected, and is recorded in every run report (tested, `cli/tests/color_data.rs`).
- Met: unit and property-based tests (e.g. `proptest`) and parser fuzzing run in CI without field data.
- Open: the step 2 LAS opens in CloudStation and in the third-party tools the team uses; its geometry against the CloudStation LAS is recorded as the baseline (`TODO`: thresholds). The owner replaced the CloudStation LAS by the vendor reports (2026-12-22); opening the file in CloudStation and other tools is a check by a person, still to do.
- Open: fix rate on survey lines is measured on the open-sky and the forest flight separately (`TODO`: thresholds); every run report records the base station information used, the satellites dropped by the SNR mask, and the fix percentage. A test covers the base RINEX without SNR. Measured on both flights ([results](docs/research/rtklib-verifikasi.md)) and reported by `ppk` and `sbet`, with the rover L1 observations below the mask (11 % and 14 %, including low satellites that the elevation mask drops anyway); thresholds are still open.
- Open: trajectory difference against CloudStation SBET is measured and a threshold is set from it (`TODO`); tests cover GNSS gaps and turns; the point cloud from the own trajectory is better than the step 2 baseline against CloudStation and GCP.
- Met on sample1 (0.143 to 0.109 m RMSE), threshold open: strip-to-strip residuals before and after adjustment are reported and improve on the step 4 result (`TODO`: threshold); GCP residuals are reported per point ([results](docs/research/validasi-gcp.md)). The own trajectory is about 0.2 m low on that flight without GCP, cause unknown ([issue 32](https://github.com/ricoadtxx/rustation/issues/32)).
- Open: colored output geometry and orthomosaic colors match CloudStation; photo color shift threshold per line `TODO`; verified on more than one flight. So far 98.7 % and 98.9 % of the points of two flights get a colour; how the colours look is still to be judged by a person, and no real orthomosaic has been tried.
- Met: parallel processing (e.g. `rayon`) gives deterministic results (tested with different thread counts for LAZ compression and colouring, and repeated runs).
- Open: parsing a 7 GB flight and the full pipeline stay within a time and memory baseline that is recorded first (`TODO`). Baseline recorded on one busy 64-thread PC: 7 GB flight, own trajectory, strip adjustment and photo colours through the app layer in 39 min; peak memory 1.8 GB with photo colours. An ordinary PC is not measured.
- Open, needs a person: a beta tester (a surveyor) runs the full path from raw files to a colored LAS in the app without errors or UI freezes; long jobs run off the UI thread and never block it (tested).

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