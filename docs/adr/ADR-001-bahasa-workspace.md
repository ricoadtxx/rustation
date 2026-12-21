# ADR-001 — Bahasa, toolchain, dan layout Cargo workspace

- Status: diterima (2026-12-20)
- Tanggal: 2026-12-20
- Pengambil keputusan: pemilik

## Konteks

AGENTS.md §3 sudah menyebut Rust dengan Cargo workspace, dan §4 sudah memuat daftar crate. Yang belum ditetapkan: versi toolchain, edition, platform dev utama, dan aturan workspace. Lingkungan dev saat ini adalah Windows 10 dengan rustc/cargo 1.100.1. Dependensi yang diusulkan di ADR lain punya MSRV: `nalgebra` 0.35 butuh Rust 1.89 ([aljabar-linear.md](../research/aljabar-linear.md)).

## Opsi

1. Toolchain mengambang (`stable`). Selalu terbaru, tetapi build bisa berubah tanpa perubahan kode.
2. Toolchain dikunci di `rust-toolchain.toml` dan dinaikkan dengan sengaja lewat PR.

## Keputusan yang diusulkan

- Bahasa Rust, edition 2024.
- Toolchain dikunci di `rust-toolchain.toml` pada `1.100.1` dengan komponen `rustfmt` dan `clippy`. Kenaikan versi lewat PR tersendiri.
- Platform dev utama: Windows (x86_64, MSVC). CI wajib hijau di macOS, Linux, dan Windows (diputuskan pemilik 2026-12-22).
- Satu Cargo workspace di root repo. Crate di folder sesuai AGENTS.md §4, nama paket `rustation-<crate>`. `[workspace.package]` memuat versi, edition, lisensi, dan `rust-version`. `[workspace.dependencies]` memusatkan versi dependensi.
- `Cargo.lock` di-commit. Gerbang memakai `--locked`.
- Lint workspace: `clippy` dengan `-D warnings`. `unwrap_used`, `expect_used`, dan `panic` ditolak di kode non-test crate jalur data (`parse`, `gnss`, `ins`, `geo`, `lasio`, `camera`).
- Scaffold dibuat di awal v0.1, bukan di Tahap 0. Spike Tahap 0 berdiri sendiri di branch `spike/*`.

## Konsekuensi

- Build bisa diulang. Pembaruan toolchain terlihat di riwayat git.
- Lint jalur data memaksa galat bertipe sejak awal (AGENTS.md §6).
- Kontributor non-Windows tetap bisa membangun, tetapi tanpa jaminan CI.

## Pertanyaan untuk pemilik

- Setuju Windows sebagai platform dev utama dan satu-satunya OS wajib di CI untuk v0.1?
