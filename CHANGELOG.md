# Changelog

User-visible changes. The "Unreleased" section is filled with every change and moves under a version number at release.

## Unreleased

### Changed
- Survey line detection keeps only lines parallel to the flight's main axis (within 5 degrees; the axis with the most parallel flight time): transit, turn and cross legs are no longer survey lines. sample1 now gives 14 lines, matching the flight plan (was 19). Changes the per-line output of `rustation ppk` and `point_source_id` in `rustation process`.
- The scanner model is the YellowScan Qube 640 (was written Qube 240). `geo::QUBE240_AXIS_MAP` is renamed `QUBE640_AXIS_MAP`; its value, measured from flight data, is unchanged.

### Added
- `rustation process --trajectory <file.sbet>` uses our own SBET instead of the `.sbg` EKF; `--gcp <file>` prints the vertical residual (dz, median within 0.5 m) of the written cloud at each GCP, per GCP and per survey line, with mean and RMSE. `point_source_id` is now the survey line number (1-based, 0 outside lines); the summary shows `trajectory:` and `lines:`. Library: `geo::{read_gcp, GcpTally}`.
- `rustation process --strips` prints the strip-to-strip vertical misadjustment of the written cloud (single returns only, 1 m cells): pairs, mean and std of |dz|, RMSE, and RMSE per survey line. Measurement only, no adjustment. Library: `geo::StripTally`.
- `rustation sbet <flight_dir> -o <out.sbet> --base-llh <lat,lon,h>`: PPK + INS forward filter + RTS smoother to an SBET trajectory at IMU rate and a `<out_stem>_smrmsg.out` accuracy file (reference point = IMU, heading `[0, 360)`, smrmsg angles in arc-minutes; see `docs/research/sbet.md`). Prints counts and statistics only. Library: `rustation_ins::{write_sbet, write_smrmsg, read_sbet, read_smrmsg}`.
- `rustation` command line skeleton: `--version` and `--help`.
- `rustation info <file|folder> [--overrides <yaml>]`: summary of a `.sbg`, `.hesai`, `.ys`, `.profile`, or `.camera` file, or of a whole flight folder (counts, clock fit, IMU time span, packet statistics). Calibration shows only a summary, never values or file names.
- `rustation process <flight_dir> -o <out.laz|out.las>`: georeferenced LAS 1.4 / LAZ in UTM from a flight folder, with `--calib`, `--zone`, `--overrides`, `--scan-angle` and `--from`/`--to`.
- `rustation ppk <flight_dir> -o <out.pos> --base-llh <lat,lon,h>`: PPK solution through RTKLIB-EX, with fix % for the whole flight and per survey line.
- `rustation ppk --base-ant-h <metres>|header`, default from the RINEX header (`ANTENNA: DELTA H/E/N`); previously the base antenna height was ignored (heights about 2 m low when --base-llh was the marker).
- `rustation ppk --base-height ellipsoid|orthometric --geoid-n <metres>`: `--base-llh` may carry an orthometric height (h = H + N). No automatic geoid model yet.
- INS RTS smoother (`rustation_ins::smooth`, library only): backward error-state smoother over the forward filter's update epochs, smoothed trajectory at IMU rate, per-epoch sigma in NED, and a forward-vs-smoothed separation summary. The forward filter emits a smoother node every 0.2 s without an update, so smoothing is accurate inside GNSS gaps.
- INS forward filter (library `rustation-ins`, no command yet): IMU reader and a 15-state error-state EKF in ECEF with PPK position updates. `rustation-gnss` also reads the `.pos` covariance terms (`PosEpoch::sd_cross_m`).
- `rustation ppk --base-height ellipsoid|orthometric --geoid-n <metres>`: `--base-llh` may carry an orthometric height (h = H + N). `--geoid-n sbg` takes N from the flight's `.sbg` (median EKF_NAV undulation); the summary shows `geoid_n_source` and `geoid_n_m`.
