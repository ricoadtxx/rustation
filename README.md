# RUSTATION

RUSTATION is an open-source tool that turns raw YellowScan UAV LiDAR field data (Qube 640, Hesai XT32M2X) into corrected, colored LAS/LAZ point clouds: it reads the sensor files, computes the trajectory (PPK + INS), georeferences the points, adjusts strips against each other and ground control points, and colors the cloud from aerial photos. It comes as a command line tool and a desktop app. It is written in Rust and targets Windows first.

**Status: pre-development (Stage 0, research and ADRs).** There is no code and no release yet. Everything below is planned, not delivered. The first release, v0.1, covers the whole path from raw files to a colored LAS. Milestones are in [ROADMAP.md](ROADMAP.md).

## Planned features (v0.1)

**Input formats**
- `.sbg` (sbgECom frames, IMU 200 Hz, real-time EKF), `.hesai` (Hesai XT32M2X packets, triple return), `.ys` (TLV header with embedded sbgECom)
- Calibration files `.profile` and `.camera` (lever arm, per-beam boresight)

**Trajectory**
- Georeferenced LAS from the real-time EKF trajectory stored in the `.sbg` file, as the first end-to-end result
- GNSS raw data to RINEX and PPK through RTKLIB
- Own INS filter with RTS smoother, SBET and smrmsg output, PDF report

**Adjustment**
- Strip adjustment (boresight, per strip, drift) with a PDF report
- Height tie to ground control points, CRS detected automatically

**Colorization**
- RGB from aerial photos or a GeoTIFF orthomosaic, written to LAS point format 7

**Output**
- LAS 1.4 (point formats 6 and 7) and LAZ

**Application**
- Desktop app: project home, multi-flight import, survey line segmentation, trajectory wizard, colorization source dialog, 3D view with color modes
- `rustation` command line
- Windows installer

Planned for v0.2: better color quality (brightness, occlusion, blending between photos) and faster colorization.

Planned for v0.3: tightly coupled INS for forest areas, where multipath degrades PPK.

## Download and install

No release yet. Releases will be published on GitHub Releases (`TODO`: URL after the repository is created), as Windows builds with a matching `.sha256` file. Builds will be unsigned at first.

## Build from source

You need [Rust via rustup](https://rustup.rs) and the MSVC Build Tools on Windows. The compiler version will be pinned in `rust-toolchain.toml` at scaffold time. There is nothing to build yet; the commands will be:

```bash
cargo build --release --workspace --locked
./target/release/rustation info <file>
```

## Known limitations

- Windows only in the first releases.
- Only the YellowScan Qube 640 and the Hesai XT32M2X are in scope. Other sensors need an ADR and owner approval.
- Quality is judged against CloudStation output and ground control points on the same flights. Thresholds are set after the first baseline exists, so no accuracy figures are promised yet.
- PPK uses RTKLIB as an external component (ADR-002, proposed).
- In v0.1, forest flights rely on an SNR mask in PPK and a loosely coupled filter; fix rate may drop under dense canopy until the tightly coupled filter arrives in v0.3.
- In v0.1 the photo trigger latency, the meaning of the small boresight angles in `.camera`, and the pairing of photos with EVENT_C on other flights are research questions to settle. Photo colors may look darker than CloudStation until v0.2.
- Orthomosaics are limited to files that fit in memory until windowed reading arrives in v0.2.
- Documentation is mostly Indonesian.

## Documentation

- [docs/plan/](docs/plan/): detailed planning, in **Indonesian**.
- [docs/adr/](docs/adr/): architecture decision records (language, RTKLIB, LAS library, numerics, GUI, validation, license, distribution).

## Contributing

See [CONTRIBUTING.md](CONTRIBUTING.md) for setup and workflow, and [ROADMAP.md](ROADMAP.md) for the milestones and open areas. The full rules for contributors and AI agents are in [AGENTS.md](AGENTS.md) (Indonesian). In short: every behavior needs automated tests, correctness of time, frames and angle signs comes before speed, and new dependencies need an ADR. The project is clean-room: no code, SDKs or binaries from the sensor vendor, CloudStation or other proprietary software.

## License

GPL-3.0 (`GPL-3.0-only`). See [LICENSE](LICENSE) and [ADR-007](docs/adr/ADR-007-lisensi.md). Bundled RTKLIB-EX is BSD-2-Clause; its notice ships with releases.