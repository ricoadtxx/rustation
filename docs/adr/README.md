# ADR

Satu keputusan per berkas: `ADR-NNN-<topik>.md`. Status: usulan, diterima, ditunda, atau digantikan. Status diterima atau ditunda hanya ditetapkan pemilik.

Daftar ADR Tahap 0 (ROADMAP.md):

| ADR | Topik | Usulan | Status |
|---|---|---|---|
| [ADR-000](ADR-000-strategi.md) | Strategi dan perbedaan dari prototipe | Rust baru dari nol, 10 perbedaan konkret | diterima |
| [ADR-001](ADR-001-bahasa-workspace.md) | Bahasa, toolchain, layout workspace | Rust 1.100.1 dikunci, edition 2024, dev Windows | diterima |
| [ADR-002](ADR-002-rtklib.md) | Integrasi RTKLIB | RTKLIB-EX 2.5.1, proses eksternal | diterima; `convbin` dan `rnx2rtkp` terverifikasi |
| [ADR-003](ADR-003-las-laz.md) | Library LAS/LAZ | `las` + `laz-parallel` | diterima |
| [ADR-004](ADR-004-numerik-ins.md) | Aljabar linear dan desain filter INS | `nalgebra`; desain filter ditunda ke v0.1 langkah 4 | A diterima, B ditunda |
| [ADR-005](ADR-005-gui.md) | Framework GUI | egui/eframe; pipeline sebagai proses anak | diterima; spike lulus di mesin dev |
| [ADR-006](ADR-006-validasi.md) | Validasi terhadap CloudStation dan GCP | crate `validate`, metrik tetap, ambang dari baseline | diterima |
| [ADR-007](ADR-007-lisensi.md) | Lisensi | GPL-3.0 | diterima |
| [ADR-008](ADR-008-distribusi.md) | Distribusi Windows | zip + `.sha256` lewat workflow sendiri, tanpa tanda tangan | diterima |
| [ADR-009](ADR-009-test-deps.md) | Dependensi property test dan fuzzing | `proptest` (dev), `libfuzzer-sys` + cargo-fuzz (CI) | diterima |
| [ADR-010](ADR-010-yaml.md) | Library YAML untuk kalibrasi | `yaml-rust2` 0.13, tanpa serde | diterima |
| [ADR-011](ADR-011-crs.md) | CRS keluaran | UTM WGS84 zona otomatis, TM Krüger orde 6 sendiri, tinggi ellipsoid | diterima |
| [ADR-013](ADR-013-bahasa-ui.md) | Bahasa UI dan mekanisme teks | Indonesia + Inggris, dipilih di pengaturan; enum + `match`, tanpa dependensi | diterima |
| [ADR-012](ADR-012-jpeg.md) | Dekoder JPEG foto udara | `zune-jpeg` 0.5 | diterima |
| [ADR-014](ADR-014-tiff.md) | Pembaca TIFF untuk ortomosaik GeoTIFF | `tiff` 0.11 | diterima |
| [ADR-015](ADR-015-dialog-berkas.md) | Dialog pilih berkas dan folder | `rfd` 0.18 | diterima |
| [ADR-016](ADR-016-berkas-proyek.md) | Ekstensi berkas proyek dan asosiasi Windows | `.rstn`, didaftarkan per pengguna lewat `reg.exe` | diterima |

Dependensi baru juga butuh ADR singkat: lisensi, ukuran, aktivitas proyek, alternatif (AGENTS.md §5).
