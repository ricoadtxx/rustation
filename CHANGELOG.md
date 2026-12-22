# Changelog

User-visible changes. The "Unreleased" section is filled with every change and moves under a version number at release.

## Unreleased

### Changed
- `rustation ppk` and `sbet` stop before RTKLIB runs when `--base-llh` is more than 100 km from the flight, and name the sign or latitude/longitude swap that would fix it.
- Desktop application: every processing run writes into its own result folder `<output>/<name>/` (`<name>_2`, ...) instead of a single `.laz` file.
- Survey line detection keeps only lines parallel to the flight's main axis (within 5 degrees; the axis with the most parallel flight time): transit, turn and cross legs are no longer survey lines. sample1 now gives 14 lines, matching the flight plan (was 19). Changes the per-line output of `rustation ppk` and `point_source_id` in `rustation process`.
- The scanner model is the YellowScan Qube 640 (was written Qube 240). `geo::QUBE240_AXIS_MAP` is renamed `QUBE640_AXIS_MAP`; its value, measured from flight data, is unchanged.

### Added
- Desktop application: trajectory wizard (real-time EKF, or own PPK + INS trajectory), calibration settings with typed or file overrides, GCP file, strip adjustment and scan angle limit, per project and per flight; "Process again" after a change. Paths can be pasted, removing a flight asks first, and cancel also stops the RTKLIB programs.
- Photo time, camera mounting, projection and JPEG decoding (library `rustation-camera`, no command yet), with `rustation_parse::summary::sbg_event_times` and `rustation_geo::AxisMap::to_rot_from`. Conventions and the 0.25 s photo latency are measured on two flights (`docs/research/kamera.md`).
- Desktop application `rustation-gui` (first part): Indonesian and English, project folders, import of several flights with a check of their files, "Process all" that resumes after a cancel or crash, a progress window with cancel, and the result of every flight. It runs the `rustation` program beside it.
- `rustation process --adjust` also writes `<out_stem>_report.html`: a self-contained page (printable to PDF) with the strip statistics before and after, per survey line, the GCP residuals and the solver figures. No correction values, positions or file names.
- `rustation process` prints which calibration it used (`calibration: flight|user`, `overrides: applied|none`); the report repeats it.
- `rustation process --apply-adjust <file>` reprocesses in one pass with the corrections of an earlier `<out_stem>_adjust.txt` (same flight, `--trajectory`, `--calib` and `--overrides`; the file records the kind of each input and is refused on a mismatch; cannot be combined with `--adjust`). The summary shows `adjust: solved|applied|none`.
- `rustation process --adjust`: strip adjustment without control. Two passes over the `.hesai` file: one boresight correction for the whole sensor plus a height offset and drift per survey line, fitted on 1 m tie cells with a robust (Huber) least-squares solve; with `--gcp` a common height offset is tied to the GCP. The LAS/LAZ is written with the corrections; the summary adds `adjust_*` lines, the strip report before (`strip_before_*`) and after (`strip_*`), and `gcp_before_rmse_dz_m`. The correction values go only to `<out_stem>_adjust.txt` (calibration values, never printed). Library: `geo::{TieCollector, Adjustment, Georeferencer::with_boresight_delta, height_jacobian}`.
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
