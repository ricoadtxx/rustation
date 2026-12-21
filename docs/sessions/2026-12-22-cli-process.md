# 2026-12-22 cli-process

- Tujuan: v0.1 langkah 2.5, `rustation process` (folder penerbangan ke LAS/LAZ UTM).
- Keputusan pemilik: `-o` wajib, `--calib` default `<flight>/calibration/LiDAR`, `--zone`, `--overrides`, `--from/--to` (detik sejak awal trajektori); intensitas = reflektivitas × 256; scan angle = `atan2(y_b, z_b)` arah sinar di body (0 nadir, + kanan) dengan filter `--scan-angle <deg>`, default tanpa batas (GUI nanti memakai parameter yang sama).
- Selesai: `cli/src/process.rs`, `Georeferencer::scan_angle_rad`, tes CLI tanpa data (20 kasus pemakaian), tes data jendela 10 s kedua penerbangan (hitungan, header LASF, jumlah titik, determinisme byte, filter scan angle).
- Run penuh sample2 (release, LAZ): 9 875 265 paket → 179 539 538 titik, 0 dibuang, 904 s (~199 rb titik/s), memori puncak 20 MB, berkas 1,17 GB.
- Tanggal berkas LAS dari paket titik pertama yang ditulis (bukan tanggal virtual pra-lock, bukan jam sistem).
- Review silang: agy tidak terpasang → fallback Codex `gpt-6-luna` (read-only). Diperbaiki: berhenti baca setelah `to` + 1 s (return bisa sedikit sebelum waktu paket), nilai opsi berawalan `--` ditolak, rentang scan angle [−π, π], SPEC dipertegas (jendela inklusif, offset di zona terpilih). Ditolak: baca balik field titik di tes data (sudah diuji di `geo`/`lasio`).
- Terbuka: throughput 199 rb titik/s (target ~1 juta/s lasio); paralelisme belum (shortcut dicatat). Run CI main macOS kadang dibatalkan karena kapasitas runner GitHub.
- Berikut: pemilik cek LAZ di Global Mapper; 2.6 menunggu LAS CloudStation; langkah 3 (GNSS/PPK).
