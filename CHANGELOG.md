# Changelog

User-visible changes. The "Unreleased" section is filled with every change and moves under a version number at release.

## Unreleased

### Changed
- The scanner model is the YellowScan Qube 640 (was written Qube 240). `geo::QUBE240_AXIS_MAP` is renamed `QUBE640_AXIS_MAP`; its value, measured from flight data, is unchanged.

### Added
- `rustation` command line skeleton: `--version` and `--help`.
- `rustation info <file|folder> [--overrides <yaml>]`: summary of a `.sbg`, `.hesai`, `.ys`, `.profile`, or `.camera` file, or of a whole flight folder (counts, clock fit, IMU time span, packet statistics). Calibration shows only a summary, never values or file names.
- `rustation process <flight_dir> -o <out.laz|out.las>`: georeferenced LAS 1.4 / LAZ in UTM from a flight folder, with `--calib`, `--zone`, `--overrides`, `--scan-angle` and `--from`/`--to`.
- `rustation ppk <flight_dir> -o <out.pos> --base-llh <lat,lon,h>`: PPK solution through RTKLIB-EX, with fix % for the whole flight and per survey line.
- `rustation ppk --base-ant-h <metres>|header`, default from the RINEX header (`ANTENNA: DELTA H/E/N`); previously the base antenna height was ignored (heights about 2 m low when --base-llh was the marker).
- `rustation ppk --base-height ellipsoid|orthometric --geoid-n <metres>`: `--base-llh` may carry an orthometric height (h = H + N). No automatic geoid model yet.
- INS forward filter (library `rustation-ins`, no command yet): IMU reader and a 15-state error-state EKF in ECEF with PPK position updates. `rustation-gnss` also reads the `.pos` covariance terms (`PosEpoch::sd_cross_m`).
- `rustation ppk --base-height ellipsoid|orthometric --geoid-n <metres>`: `--base-llh` may carry an orthometric height (h = H + N). `--geoid-n sbg` takes N from the flight's `.sbg` (median EKF_NAV undulation); the summary shows `geoid_n_source` and `geoid_n_m`.
