# ADR

Satu keputusan per berkas: `ADR-NNN-<topik>.md`. Status: usulan, diterima, ditunda, atau digantikan. Status diterima atau ditunda hanya ditetapkan pemilik.

Daftar ADR Tahap 0 (ROADMAP.md):

| ADR | Topik | Usulan | Status |
|---|---|---|---|
| [ADR-000](ADR-000-strategi.md) | Strategi dan perbedaan dari prototipe | Rust baru dari nol, 10 perbedaan konkret | usulan |
| [ADR-001](ADR-001-bahasa-workspace.md) | Bahasa, toolchain, layout workspace | Rust 1.100.1 dikunci, edition 2024, dev Windows | usulan |
| [ADR-002](ADR-002-rtklib.md) | Integrasi RTKLIB | RTKLIB-EX 2.5.1, proses eksternal | usulan |
| [ADR-003](ADR-003-las-laz.md) | Library LAS/LAZ | `las` + `laz-parallel` | usulan |
| [ADR-004](ADR-004-numerik-ins.md) | Aljabar linear dan desain filter INS | `nalgebra`; desain filter ditunda ke v0.1 langkah 4 | usulan |
| [ADR-005](ADR-005-gui.md) | Framework GUI | egui/eframe, syarat spike penampil | usulan |
| [ADR-006](ADR-006-validasi.md) | Validasi terhadap CloudStation dan GCP | crate `validate`, metrik tetap, ambang dari baseline | usulan |
| [ADR-007](ADR-007-lisensi.md) | Lisensi | opsi netral, pemilik memilih | menunggu pemilik |
| [ADR-008](ADR-008-distribusi.md) | Distribusi Windows | zip + `.sha256` lewat `dist`, tanpa tanda tangan | usulan |

Dependensi baru juga butuh ADR singkat: lisensi, ukuran, aktivitas proyek, alternatif (AGENTS.md §5).
