# Changelog

User-visible changes. The "Unreleased" section is filled with every change and moves under a version number at release.

## Unreleased

### Added
- `rustation` command line skeleton: `--version` and `--help`.
- `rustation info <file|folder> [--overrides <yaml>]`: summary of a `.sbg`, `.hesai`, `.ys`, `.profile`, or `.camera` file, or of a whole flight folder (counts, clock fit, IMU time span, packet statistics). Calibration shows only a summary, never values or file names.
