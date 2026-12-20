# Contributing

Thanks for helping with RUSTATION. The full project rules are in [AGENTS.md](AGENTS.md) (Indonesian). This page is the English summary for human contributors. Where the two disagree, AGENTS.md wins.

## Getting started

```bash
git clone https://github.com/ricoadtxx/rustation.git
cd rustation
cargo build --workspace          # the toolchain installs itself from rust-toolchain.toml (pinned at scaffold, ADR-001)
cargo run -p rustation-cli -- info <file>
```

You need the MSVC Build Tools on Windows. RTKLIB / `convbin` is called as an external program; its location is read from the config file (ADR-002).

Read the `SPEC.md` of the crate you work in before changing it. Each one states the crate's purpose, public API, invariants and non-goals.

| Crate | What it does |
|---|---|
| `parse` | Readers for `.sbg`, `.hesai`, `.ys` and the `.profile` / `.camera` calibration files |
| `gnss` | convbin / RTKLIB wrapper, UBX → RINEX, PPK configuration |
| `ins` | INS filter, RTS smoother, SBET and smrmsg writer |
| `geo` | Georeferencing, strip adjustment, CRS transforms, GCP |
| `lasio` | LAS 1.4 / LAZ writer (point formats 6 and 7) |
| `camera` | Photo time, camera pose, projection, orthomosaic, occlusion |
| `cli` | The `rustation` command line |
| `gui` | The desktop app (after ADR-005) |
| `validate` | Comparison and reports against CloudStation and GCP |

## Picking a task

Take an issue labelled `help wanted` or `good first issue`, and comment on it before you start so two people do not work on the same thing. For anything not in an issue, open one first. [ROADMAP.md](ROADMAP.md) shows where the project is going.

## Rules that matter most

1. **Correct before fast.** A small error in time, coordinate frame or angle sign breaks the whole point cloud.
2. **Every behavior has an automated test.** A feature without a test does not exist. Parsers also need property-based tests and fuzzing; numeric code needs edge cases (GNSS gaps, turns, empty data, swapped latitude/longitude signs). Never delete or weaken a test to make CI green.
3. **Reuse before writing.** PPK comes from RTKLIB; wrap it, do not rewrite it. LAS/LAZ and linear algebra come from the libraries chosen in the ADRs.
4. **Numeric rules.** Use `f64` and SI units inside the code; degrees only at the I/O boundary. There is one GPST time type and one place where sensor, UTC and EVENT_C times are converted. Do not compare floats with `==` or ad hoc epsilons: tolerances live in one place and are documented. Results must be deterministic, also with parallel processing. No `unwrap` or panic on the data path.
5. **Ask the owner first** before you add a dependency (it needs a short ADR in `docs/adr/`: license, size, activity, alternatives), change the validated RTKLIB settings, the time system, or the frame and angle conventions, change the INS filter design, an output format (SBET, LAS) or a public API, change a numeric tolerance, or delete a test.
6. **Judge quality with numbers.** Compare against CloudStation output and GCP on the same flights, not by looking at a viewer. Record the result in the PR when you touch the trajectory, georeferencing or colors.
7. **Clean-room.** Format knowledge comes from public documentation and test data. Never copy code, SDKs, assets or binaries from the sensor vendor, CloudStation or other proprietary software. No proprietary or paid dependencies.
8. **No field data in git.** Raw flights, GCP and client data stay out of the repository. Sample flights live in `data/` outside git (only `data/MANIFEST.md` is committed); only small fixtures in `tests/` are committed.
9. **Licensing.** The project is licensed under GPL-3.0 (`GPL-3.0-only`, see [LICENSE](LICENSE) and ADR-007). By contributing you agree your contribution is licensed under GPL-3.0.

## Before you open a pull request

Run the same gate as CI:

```bash
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace --locked
cargo test --workspace --locked --release
```

Tests that need flight data read it from the folder in `RUSTATION_DATA` and are skipped when it is not set. Set `RUSTATION_REQUIRE_DATA=1` to make missing data a failure. Say so in the PR if you could not run them.

Then:
- Branch from `main` as `feat/<crate>-<topic>`, `fix/...`, `refactor/...` or `docs/...`. Nobody pushes to `main` directly.
- Small commits in [Conventional Commits](https://www.conventionalcommits.org) form, for example `feat(parse): decode IMU_SHORT frames`.
- If you changed a public API, update that crate's `SPEC.md` in the same PR.
- Note user-visible changes in `CHANGELOG.md` under the next version.
- The PR description has 3–5 lines of summary, the risks, the tests you added and, where relevant, measurements (benchmark or CloudStation/GCP comparison). CI on Windows must be green.

## Review

Every PR gets a correctness review: time, frames, angle signs, units and precision, not only style. The author is never the only reviewer. Some reviews and some code in this project come from AI agents; their output gets the same gate and the same human sign-off as anyone's. The owner merges.

## Language

Code, comments, identifiers, commit messages and PRs are in English. Planning documents, ADRs and user documentation are mostly in Indonesian; ask in the issue if something is unclear.