# ADR-010 — Library YAML untuk kalibrasi

- Status: diterima (2026-12-20)
- Tanggal: 2026-12-20
- Pengambil keputusan: pemilik

## Konteks

Berkas kalibrasi YellowScan `.profile` (LiDAR) dan `.camera` berformat YAML (riset [calib.md](../research/calib.md)). Berkas penimpaan pengguna memakai kunci yang sama, jadi juga YAML. Dependensi baru butuh ADR singkat (AGENTS.md §5).

## Keputusan

`yaml-rust2` 0.13 di `parse`, dengan `default-features = false`.

| Dependensi | Lisensi | Versi | Aktivitas |
|---|---|---|---|
| `yaml-rust2` | MIT OR Apache-2.0 | 0.13.2 | repo Ethiraric/yaml-rust2, push terakhir 2026-11-21 |
| `arraydeque` (transitif) | MIT OR Apache-2.0 | 0.5.1 | |
| `hashlink` (transitif) | MIT OR Apache-2.0 | 0.12.3 | |
| `hashbrown` (transitif) | MIT OR Apache-2.0 | 0.17.2 | |
| `foldhash` (transitif) | Zlib | 0.2.0 | |

- Pure Rust, tanpa serde dan tanpa proc-macro. Total 5 crate baru (`cargo tree -p rustation-parse -e normal`).
- Semua lisensi sudah diizinkan `deny.toml` (Zlib sudah ada di daftar).
- Masukan dibatasi 1 MiB sebelum diberikan ke `yaml-rust2`, dan alias YAML ditolak lewat pemindaian event sebelum pohon dibangun: loader DOM menyalin setiap alias, sehingga dokumen kecil bisa mengembang tanpa batas.

## Alternatif yang ditolak

- `saphyr`: penerus `yaml-rust2` dari pengembang yang sama, tetapi masih 0.x dan API-nya masih berubah.
- `serde_yaml`: diarsipkan. `serde_norway` (fork): menarik serde dan proc-macro untuk dua berkas kecil.
- Parser buatan sendiri: subset YAML yang dipakai vendor tidak terdokumentasi, jadi rapuh terhadap perubahan kecil format.

## Konsekuensi

- Waktu kompilasi `parse` sedikit bertambah.
- Bila `saphyr` stabil (1.0), pindah layak dipertimbangkan; API `calib` tidak mengekspos tipe `yaml-rust2`, jadi pindah tidak mengubah API publik.
