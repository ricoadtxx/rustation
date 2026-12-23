# RUSTATION

RUSTATION is an open-source tool that turns raw YellowScan UAV LiDAR field data (Qube 640, Hesai XT32M2X) into corrected, colored LAS/LAZ point clouds: it reads the sensor files, computes the trajectory (PPK + INS), georeferences the points, adjusts strips against each other and ground control points, and colors the cloud from aerial photos. It comes as a command line tool and a desktop app. It is written in Rust and targets Windows first.

**Status: v0.1 in preparation. There is no release yet.** The pipeline and the desktop app are in the code and still being tested against reference results; no accuracy figure is promised. Milestones are in [ROADMAP.md](ROADMAP.md).

User guide: [English](docs/user/guide.md), [Indonesian](docs/user/panduan.md).

## Features

**In the code now**
- Readers for `.sbg`, `.hesai` (triple return), `.ys`, `.profile` and `.camera` files
- PPK through RTKLIB-EX, own INS filter with RTS smoother, SBET and smrmsg output
- Georeferencing to LAS 1.4 (point format 6) or LAZ in UTM WGS84 with ellipsoid heights, from the real-time EKF or the own trajectory
- Strip adjustment, ground control point check and height tie, PDF report
- `rustation` command line
- Colouring from aerial photos or a GeoTIFF orthomosaic (LAS point format 7)
- Desktop app (Indonesian and English): projects, several flights with resume, trajectory, calibration and colour settings, 3D viewer with a line timeline

**Later**
- v0.2: better colour quality (occlusion, blending between photos) and faster colouring
- v0.3: tightly coupled INS for forest areas

## Download and install

No release yet. Releases will be published on [GitHub Releases](https://github.com/ricoadtxx/rustation/releases) for Windows x86_64: an installer (`rustation-<version>-setup.exe`, no administrator rights needed) and a zip that runs without installation, each with a matching `.sha256` file. Both include RTKLIB. The builds are not signed, so Windows SmartScreen warns and Smart App Control may block them. See the [user guide](docs/user/guide.md).

## Build from source

You need [Rust via rustup](https://rustup.rs) and the MSVC Build Tools on Windows. The compiler version is pinned in `rust-toolchain.toml`.

```bash
cargo build --release --locked -p rustation-cli -p rustation-gui
./target/release/rustation --help
```

PPK needs `convbin` and `rnx2rtkp` from RTKLIB-EX 2.5.1, in a folder `rtklib/` beside the program or named by the `RUSTATION_RTKLIB` environment variable. The release zip and installer are made by `dist/package.ps1` (needs [cargo-about](https://github.com/EmbarkStudios/cargo-about) and [Inno Setup 6](https://jrsoftware.org/isinfo.php)).

## Known limitations

- Windows only in the first releases.
- Only the YellowScan Qube 640 and the Hesai XT32M2X are in scope. Other sensors need an ADR and owner approval.
- Quality is judged against CloudStation output and ground control points on the same flights. Thresholds are not set yet.
- Forest flights rely on an SNR mask in PPK and a loosely coupled filter; the fix rate may drop under dense canopy.
- One UTM zone per flight; heights are ellipsoidal.

## Documentation

- [docs/plan/](docs/plan/): detailed planning, in **Indonesian**.
- [docs/user/](docs/user/): user guides.
- [docs/adr/](docs/adr/): architecture decision records (language, RTKLIB, LAS library, numerics, GUI, validation, license, distribution).

## Contributing

See [CONTRIBUTING.md](CONTRIBUTING.md) for setup and workflow, and [ROADMAP.md](ROADMAP.md) for the milestones and open areas. The full rules for contributors and AI agents are in [AGENTS.md](AGENTS.md) (Indonesian). In short: every behavior needs automated tests, correctness of time, frames and angle signs comes before speed, and new dependencies need an ADR. The project is clean-room: no code, SDKs or binaries from the sensor vendor, CloudStation or other proprietary software.

## License

GPL-3.0 (`GPL-3.0-only`). See [LICENSE](LICENSE) and [ADR-007](docs/adr/ADR-007-lisensi.md). Bundled RTKLIB-EX is BSD-2-Clause; its notice ships with releases.