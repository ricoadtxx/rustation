# ADR-009 — Dependensi untuk property test dan fuzzing

- Status: diterima (2026-12-20)
- Tanggal: 2026-12-20
- Pengambil keputusan: pemilik

## Konteks

AGENTS.md §6 mewajibkan property test dan fuzzing untuk setiap parser. Dependensi baru butuh ADR singkat (AGENTS.md §5). Parser pertama adalah `parse::sbg` (v0.1 langkah 1.1).

## Keputusan

| Dependensi | Dipakai di | Lisensi | Versi | Aktivitas |
|---|---|---|---|---|
| `proptest` | dev-dependency `parse` (crate lain menyusul) | MIT OR Apache-2.0 | 1.12.0 | repo proptest-rs/proptest, push terakhir 2026-10-10 |
| `libfuzzer-sys` | hanya workspace `fuzz/` | (MIT OR Apache-2.0) AND NCSA | 0.4.x | repo rust-fuzz/libfuzzer, push terakhir 2026-06-04 |
| `cargo-fuzz` (alat, bukan dependensi crate) | job CI `fuzz` | MIT OR Apache-2.0 | 0.13.2 | repo rust-fuzz/cargo-fuzz, push terakhir 2026-12-16 |

- Keduanya tidak masuk ke biner rilis: `proptest` hanya dev-dependency, dan `fuzz/` adalah workspace terpisah yang dikecualikan dari workspace utama.
- Fuzzing berjalan di job CI Linux dengan toolchain nightly, karena cargo-fuzz membutuhkan nightly dan libFuzzer. Build utama tetap memakai toolchain stabil 1.100.1 (ADR-001).
- `deny.toml` menambah `NCSA` ke daftar lisensi yang diizinkan (untuk libFuzzer), dan memeriksa `fuzz/Cargo.toml` juga.

## Alternatif yang ditolak

- Generator acak buatan sendiri (seperti spike): tanpa shrinking dan cakupan lebih lemah.
- `quickcheck`: kurang aktif dan tanpa strategi komposit sekaya proptest.
- Fuzzing hanya lewat proptest: tidak memberi fuzzing berpandu cakupan (coverage-guided) yang diminta AGENTS.md.

## Konsekuensi

- Waktu kompilasi test bertambah (`proptest`).
- CI punya job ketiga (`fuzz`, ±60 detik fuzzing per target).
