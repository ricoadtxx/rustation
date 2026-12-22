# Rencana rinci: Tahap 0 dan v0.1

Ringkasan berbahasa Inggris dan exit criteria lengkap ada di [ROADMAP.md](../../ROADMAP.md). Dokumen ini memecah pekerjaan menjadi tugas sesi dan mencatat statusnya. Setiap tugas mengikuti alur AGENTS.md §8. Tugas yang lebih dari satu sesi dipecah dulu.

## Tahap 0 — Riset dan ADR

| Exit criterion | Status | Bukti / yang ditunggu |
|---|---|---|
| 1. Setiap ADR diterima atau ditunda pemilik | selesai (2026-12-20) | [docs/adr/](../adr/README.md) |
| 2. ADR-000 memuat perbedaan konkret dari prototipe | selesai | [ADR-000](../adr/ADR-000-strategi.md) |
| 3. Penerbangan uji di `data/` + angka acuan CloudStation di MANIFEST | sebagian: sample1 (terbuka) dan sample2 (hutan) ada; angka acuan belum | keluaran CloudStation dari pemilik |
| 4. Spike membaca `.sbg` dan mendekode IMU | selesai | [spike-sbg.md](../research/spike-sbg.md), kode kini di `parse/src/sbg/` (branch spike dihapus) |
| 5. Keputusan RTKLIB tercatat di ADR-002 | selesai; `convbin` dan `rnx2rtkp` terverifikasi | [ADR-002](../adr/ADR-002-rtklib.md) |

Pekerjaan lanjutan (status ADR dan `TODO` AGENTS.md §1, §3, §13 sudah diperbarui 2026-12-20):
- Verifikasi ADR-002: rilis, hash, `convbin`, dan `rnx2rtkp` selesai ([rtklib-verifikasi.md](../research/rtklib-verifikasi.md)). Kebenaran fix sample2 dinilai setelah SBET CloudStation ada.
- Isi angka acuan CloudStation di `data/MANIFEST.md`.

## v0.1 — Pecahan tugas

Urutan mengikuti ROADMAP.md. Setiap langkah diukur terhadap baseline langkah sebelumnya.

### Langkah 0: Scaffold (selesai 2026-12-20)
- Workspace Cargo sesuai ADR-001, `rust-toolchain.toml`, crate kosong dengan `SPEC.md`, crate `testdata` (helper `data_file` dan `RUSTATION_REQUIRE_DATA`), workflow CI `ci` (fmt, clippy, test debug dan release) di Windows.
- `cargo-deny` (lisensi, bans, sumber) berjalan di CI sebagai job Linux, karena action-nya berbasis Docker.

### Langkah 1: Parser dan CLI (selesai 2026-12-20)
1. `parse::sbg`: frame sbgECom (dari spike), UTC_TIME, IMU_SHORT, EKF_NAV, EKF_EULER (32 B), EVENT_C, aliran GPS1_RAW. Property test dan fuzzing. Selesai 2026-12-20: `rustation_parse::sbg` ([parse/SPEC.md](../../parse/SPEC.md)), `proptest` dan cargo-fuzz ([ADR-009](../adr/ADR-009-test-deps.md)), job CI `fuzz`.
2. Modul waktu: tipe GPST, model jam dari UTC_TIME, wrap, leap second. Diuji pada kedua penerbangan. Selesai 2026-12-20: crate `rustation-time` ([time/SPEC.md](../../time/SPEC.md)).
3. `parse::hesai`: header dan paket XT32M2X, triple return, filter derau jarak dekat. Selesai 2026-12-20: `rustation_parse::hesai` ([parse/SPEC.md](../../parse/SPEC.md), riset [hesai.md](../research/hesai.md)).
4. `parse::ys`: TLV dan salinan sbgECom. Selesai 2026-12-20: `rustation_parse::ys` (header dan lever arm antena GNSS; riset [ys.md](../research/ys.md)).
5. `parse::calib`: `.profile` dan `.camera`, plus penimpaan oleh pengaturan pengguna. Selesai 2026-12-20: `rustation_parse::calib` (`.profile`, `.camera`, berkas penimpaan YAML; riset [calib.md](../research/calib.md), [ADR-010](../adr/ADR-010-yaml.md)).
6. `rustation info` untuk setiap format. Selesai 2026-12-20: `rustation info <berkas|folder> [--overrides <yaml>]` ([cli/SPEC.md](../../cli/SPEC.md)); ringkasan di `rustation_parse::summary`.

### Langkah 2: Irisan end-to-end pertama
Terlalu besar untuk satu PR, dan sebagian terblokir: belum ada LAS CloudStation di `data/` untuk baseline, serta rotasi sensor ke body (`R_bs`) dan CRS belum diputuskan. Dipecah:

| Sub-langkah | Isi | Status |
|---|---|---|
| 2.1 | `lasio`: penulis LAS 1.4 PDRF 6/7 dan LAZ streaming; uji risiko ADR-003 (header, determinisme, memori) | selesai 2026-12-21 ([lasio/SPEC.md](../../lasio/SPEC.md)); cek Global Mapper dan CloudStation oleh pemilik menunggu |
| 2.2 | Dokumen konvensi frame di `docs/` dan tipe `geo` | selesai 2026-12-21 ([docs/frames.md](../frames.md), [geo/SPEC.md](../../geo/SPEC.md)); konvensi berlabel asumsi dicek di 2.4 |
| 2.3 | Interpolasi trajektori EKF real-time (`ins`/`geo`) | selesai 2026-12-21 (`geo::trajectory`, [geo/SPEC.md](../../geo/SPEC.md), [docs/frames.md](../frames.md)); hanya sampel mode 4, linear ECEF + slerp, celah maks 50 ms |
| 2.4a | Georeferensi dan `R_nominal`, cek waktu Hesai | selesai 2026-12-22 (`geo::georef`, [georef-axis.md](../research/georef-axis.md)); `QUBE640_AXIS_MAP` = `AxisMap::ALL[19]`, waktu paket UTC |
| 2.4b | ADR CRS dan proyeksi UTM (Transverse Mercator sendiri, zona otomatis, tinggi ellipsoid) | selesai 2026-12-22 |
| 2.5 | `rustation process` (parse, georeferensi, `lasio`) | selesai 2026-12-22 ([cli/SPEC.md](../../cli/SPEC.md)); satu penerbangan penuh 179,5 juta titik dalam 904 s, memori puncak 20 MB; cek Global Mapper oleh pemilik menunggu |
| 2.6 | `validate`: angka acuan dari laporan vendor (SBET, strip adjustment, GCP) di `data/MANIFEST.md`; LAS CloudStation tidak dibutuhkan (pemilik 2026-12-22) | digabung ke langkah 4d dan 5 |

Keputusan pemilik untuk 2.1: waktu GPS = Adjusted Standard GPS Time, skala koordinat 0,001 m, alat pihak ketiga = Global Mapper (dicek manual, bukan di CI).

### Langkah 3: GNSS dan PPK
- `gnss`: GPS1_RAW → UBX → RINEX (`convbin`), konfigurasi `rnx2rtkp` bertipe, SNR mask per frekuensi, parser `.pos`, ringkasan fix %.

| Sub-langkah | Isi | Status |
|---|---|---|
| 3a | Library `gnss`: UBX, `convbin`, konfigurasi bertipe, `rnx2rtkp` dengan sukses dinilai dari keluaran, parser `.pos`; RTKLIB-EX diunduh dan dicek hash di CI Windows | selesai 2026-12-22 ([gnss/SPEC.md](../../gnss/SPEC.md)); fix 99,53% / 97,24% |
| 3b | `rustation ppk` (posisi base diisi pengguna) dan fix % per jalur survei | selesai 2026-12-22 ([cli/SPEC.md](../../cli/SPEC.md), `geo::survey_lines`); fix di jalur 99,93% / 98,51% |

### Langkah 4: Trajektori sendiri (SBET)
- Putuskan bagian B ADR-004 (desain filter) berdasarkan prototipe filter, lalu INS + smoother RTS, penulis SBET dan smrmsg, laporan.
- `validate`: trajektori vs SBET CloudStation.

| Sub-langkah | Isi | Status |
|---|---|---|
| 4a | ADR-004 B; filter maju ES-EKF 15 state loosely coupled | selesai 2026-12-22 (PR #23) |
| 4b | Smoother RTS dengan node berkala 0,2 s | selesai 2026-12-22 (PR #25); outage 10 s p95 tengah 0,06 / 0,03 m |
| 4c | Penulis SBET + smrmsg, `rustation sbet` | selesai 2026-12-22 ([sbet.md](../research/sbet.md)) |
| 4d | Perbandingan dengan laporan SBET vendor (keputusan pemilik: laporan cukup, tanpa SBET per epoch) | selesai 2026-12-22 untuk angka laporan sample1; posisi absolut dicek lewat GCP di langkah 5 |

### Langkah 5: Strip adjustment dan GCP
- Strip adjustment wajib jalan tanpa GCP; GCP opsional (hanya sample1 yang punya). Acuan: laporan strip vendor sample1 di `data/MANIFEST.md`.
- Koreksi butuh data sensor mentah (boresight), jadi GCP dan selisih strip dihitung di dalam pipeline `process`, bukan dari LAS.

| Sub-langkah | Isi | Status |
|---|---|---|
| 5a | `process --trajectory <sbet>` dan `--gcp <file>`: residual tinggi per GCP dan per jalur; `point_source_id` = nomor jalur | selesai 2026-12-22 ([validasi-gcp.md](../research/validasi-gcp.md)); sample1 RMSE 0,221 m (vendor awal 0,185 m) |
| 5b | Selisih tinggi antar-strip di area tumpang-tindih (mean, std, RMSE), `process --strips` | selesai 2026-12-22; sample1 RMSE 0,142 m sebelum koreksi (vendor awal 0,094 m) |
| 5c | Strip adjustment robust: boresight + koreksi per strip, iteratif, tanpa GCP; ikatan tinggi GCP opsional (`process --adjust`) | selesai 2026-12-22; sample1 strip 0,143 → 0,109 m, GCP 0,221 → 0,047 m (vendor akhir 0,075 / 0,048) |
| 5d | Laporan HTML dan proses ulang dengan koreksi tersimpan (`--apply-adjust`) | selesai 2026-12-22; laporan HTML bisa dicetak ke PDF (PDF langsung butuh dependensi baru, tidak dibuat); proses ulang satu lintasan 940 s, dua lintasan 1683 s |

### Langkah 6: Pewarnaan

| Sub-langkah | Isi | Status |
|---|---|---|
| 6a | Crate `camera`: waktu foto, pemasangan, proyeksi, dekode JPEG; konvensi dan latensi diukur pada kedua penerbangan | selesai 2026-12-22 ([kamera.md](../research/kamera.md), [ADR-012](../adr/ADR-012-jpeg.md)); latensi 0,25 ± 0,02 s |
| 6b | `process` mewarnai titik dari foto paling tengah, LAS PDRF 7 RGB 16 bit | selesai 2026-12-22 (`--color`, `--progress`; hasil ukur di [kamera.md](../research/kamera.md)) |
| 6c | Ortomosaik GeoTIFF (berkas yang muat di memori) | selesai 2026-12-22 (`process --ortho`, [ADR-014](../adr/ADR-014-tiff.md)); diuji dengan GeoTIFF sintetis |

### Langkah 7: Aplikasi desktop dan paket Windows

| Sub-langkah | Isi | Status |
|---|---|---|
| 7.0 | Spike penampil (ADR-005) dan ADR bahasa UI (ADR-013) | selesai 2026-12-22 ([spike-gui.md](../research/spike-gui.md)) |
| 7a | Kerangka aplikasi: pengaturan, dua bahasa, beranda proyek, impor banyak penerbangan yang bisa dilanjutkan, proses anak dengan overlay progres dan pembatalan | selesai 2026-12-22 ([gui/SPEC.md](../../gui/SPEC.md)); NVDA/Narrator dan navigasi keyboard menunggu uji manusia |
| 7b | Wizard trajektori (koordinat base, cek tanda lintang/bujur, datum tinggi), pengaturan kalibrasi, GCP, dan strip adjustment | selesai 2026-12-22 ([gui/SPEC.md](../../gui/SPEC.md)); NVDA/Narrator dan uji dengan data asli lewat aplikasi menunggu |
| 7c | Timeline per jalur dan penampil 3D dengan mode warna | selesai 2026-12-22; GPU lemah belum diuji |
| 7d | Dialog sumber warna (foto atau ortomosaik), setelah 6b dan 6c | selesai 2026-12-22; kedua penerbangan diproses lewat lapisan pekerjaan aplikasi (tanpa jendela); ortomosaik nyata belum diuji |
| 7e | Paket Windows (zip lewat workflow sendiri, ADR-008), panduan pengguna; tag rilis oleh pemilik | paket dan panduan dibuat 2026-12-22 (`dist/`, [panduan](../user/panduan.md)); uji di PC bersih, workflow di CI, dan tag rilis belum |
