# ADR-004 — Aljabar linear dan desain filter INS

- Status: bagian A diterima (2026-12-20); bagian B diputuskan 2026-12-22 (persetujuan rencana tetap pemilik)
- Tanggal: 2026-12-20
- Pengambil keputusan: pemilik

## Konteks

Filter INS dan smoother RTS ditulis sendiri (AGENTS.md §5). Desain filternya diputuskan di ADR ini, tidak diasumsikan. Dua hal perlu dipisahkan: library aljabar linear (dibutuhkan sejak scaffold) dan desain filter (dibutuhkan di v0.1 langkah 4). Riset: [aljabar-linear.md](../research/aljabar-linear.md).

## A. Library aljabar linear

Fakta utama (dicek ulang di crates.io, 2026-12-20):
- `nalgebra` 0.35.0, Apache-2.0, MSRV 1.89. Menyediakan matriks ukuran tetap (`SMatrix<f64, N, N>`) dan dinamis, Cholesky/QR/SVD/LU/LDL, `UnitQuaternion<f64>`, dan tidak punya paralelisme internal.
- `faer` 0.24.4, MIT. Ditujukan untuk matriks dense sedang-besar dan punya paralelisme internal.
- `ndarray-linalg` butuh backend LAPACK eksternal (MKL proprietary, OpenBLAS butuh build C/Fortran).
- `glam` punya tipe f64, tetapi maksimal 4×4.

Keputusan yang diusulkan: **`nalgebra`** untuk `ins`, `geo`, `gnss`, dan `camera`. Tipe frame dan rotasi milik RUSTATION dibangun di atasnya (AGENTS.md §6). `faer` hanya dipertimbangkan lewat ADR terpisah bila strip adjustment menghasilkan sistem normal besar dan ada angka yang mendukungnya.

## B. Desain filter INS (diputuskan 2026-12-22)

**Keputusan (persetujuan rencana tetap pemilik):** error-state EKF loosely coupled, 15 state (posisi, kecepatan, sikap, bias akselerometer, bias giroskop) di frame ECEF; sigma minimal float 0,30 m dan fix 0,02 m sebagai parameter (`InsConfig`); smoother RTS di langkah 4b; state tambahan (faktor skala, lever arm) hanya bila angka 4d menuntut. Implementasi: `ins/` (langkah 4a). Catatan dari data: laporan Qinertia sample1 memperkirakan bias giroskop sampai sekitar 360 °/jam dan faktor skala giroskop sampai 7000 ppm, jadi faktor skala adalah kandidat pertama; getaran membuat densitas derau harus disetel dari NIS, bukan dari lembar data.

Usulan awal yang mendasarinya:
- v0.1: error-state EKF loosely coupled. Pembaruan posisi dari `.pos` RTKLIB, dengan langkah pembaruan GNSS yang modular supaya observasi mentah bisa ditambahkan di v0.3.
- State dasar 15 (galat posisi, kecepatan, sikap, bias akselerometer, bias giroskop), dengan kandidat tambahan yang dinilai dari data (faktor skala, lever arm). Prototipe memakai 24 state. Jumlah final ditetapkan dengan pengukuran terhadap SBET CloudStation, bukan disalin.
- Sigma solusi float RTKLIB tidak dipercaya mentah-mentah. Prototipe menemukan sigma float terlalu yakin dan memakai sigma minimal 30 cm. Batas bawah ini menjadi parameter yang diuji.
- Smoother RTS di atas hasil filter maju. Kasus tepi wajib diuji: celah GNSS, belokan, data kosong, Cholesky gagal yang dikembalikan sebagai `Result`.
- v0.3: tightly coupled dengan kriteria terukur pada penerbangan hutan (ROADMAP v0.3).

Bagian B diputuskan setelah prototipe filter maju berjalan pada sample1 dan sample2 (hasil di `docs/frames.md` dan PR langkah 4a).

## Hasil

Bagian A dipakai pertama kali di `geo` (v0.1 langkah 2.2): `nalgebra` 0.35.0 dengan `default-features = false, features = ["std"]`. `cargo tree -p rustation-geo -e normal` menunjukkan 12 crate (termasuk `nalgebra`): approx, bytemuck, matrixmultiply, num-complex, num-integer, num-rational, num-traits, rawpointer, simba, typenum, wide. Lisensinya Apache-2.0 (`nalgebra`, `approx`, `simba`), MIT atau Apache-2.0 (num-*, typenum, matrixmultiply, rawpointer), dan Zlib atau Apache-2.0 atau MIT (`bytemuck`, `wide`); semuanya ada di daftar izin `deny.toml`.

## Konsekuensi

- Satu dependensi matriks untuk semua crate numerik. Waktu kompilasi diukur di CI (`cargo build --timings`).
- Determinisme dijaga dengan jalur skalar tanpa paralelisme internal. Diuji dengan hash keluaran antar-run.

## Pertanyaan untuk pemilik

- Setuju menambah dependensi `nalgebra` (Apache-2.0)?
- Setuju bagian B (desain filter) ditunda ke awal v0.1 langkah 4?
- Determinisme yang dituntut: cukup antar-run di mesin yang sama, atau bit-identik antar mesin?
