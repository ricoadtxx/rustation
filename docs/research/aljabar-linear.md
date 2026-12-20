# Riset: aljabar linear dan rotasi (input ADR-004)

Tanggal riset: 2026-12-20. Nomor [n] merujuk daftar Sumber. "Asumsi" berarti belum ada sumber yang dibuka.

## Ringkasan

- Kebutuhan: EKF dengan state 15-21 dimensi (matriks berukuran tetap), smoother RTS, Cholesky/QR/SVD kecil, kuaternion dan rotasi f64.
- `nalgebra` 0.35.0 (Apache-2.0) memuat semuanya: matriks ukuran tetap dan dinamis, dekomposisi, `UnitQuaternion` generik atas f64. Rekomendasi: `nalgebra`.
- `faer` ditujukan untuk matriks sedang-besar dan tidak cocok sebagai inti filter 15-21 state. `ndarray` hanya untuk array, dekomposisi memerlukan LAPACK eksternal. `glam` punya tipe f64 tetapi tidak punya matriks 15x15.

## Temuan

| Aspek | nalgebra | faer | ndarray (+ ndarray-linalg) | glam |
|---|---|---|---|---|
| Versi | 0.35.0, diperbarui 2026-05-24 [1] | 0.24.4, 2026-06-24 [2] | 0.17.2, 2026-01-10 [3]; ndarray-linalg 0.18.1, 2026-01-12 [4] | 0.34.3, 2026-11-08 [5] |
| Lisensi | Apache-2.0 [1][6] | MIT [2] | MIT OR Apache-2.0 [3]; linalg Apache-2.0 atau MIT [4] | MIT OR Apache-2.0 [5] |
| Repo | github.com/dimforge/nalgebra | Codeberg (GitHub hanya mirror) [2][7] | github.com/rust-ndarray/ndarray | -- |
| Fokus | Umum, termasuk ukuran tetap | Matriks dense sedang-besar; "not ... low-dimensional graphics or game math" [8] | Array N-dimensi | Matematika 3D game/grafis [5] |
| f64 | Generik atas skalar [9] | Ya (generik, asumsi untuk f64 karena pustaka umum) | Ya (generik) | Tipe `DVec3`, `DQuat`, `DMat3`, `DMat4` [10] |
| Ukuran tetap di stack | Ya: `Matrix4::new`, `Vector4`, `Matrix4x3` di panduan [11]; matriks tetap 15x15 (asumsi: `SMatrix<f64,15,15>` didukung lewat const generic, tidak dibuka di halaman) | Tidak diuraikan di dokumentasi yang dibuka [8]: `Mat` berukuran dinamis | Tidak (alokasi heap), asumsi untuk `Array2` | Hanya sampai 4x4 |
| Cholesky/QR/SVD | Cholesky, QR, SVD, LU, Schur [11]; 0.35.0 menambah LDL Bunch-Kaufman (`LBLT`) [12] | LLT, LBLT, LU, QR, SVD, eigen [8] | Lewat ndarray-linalg; wajib satu backend LAPACK (openblas/netlib/MKL), diuji x86_64 [4] | Tidak ada |
| Rotasi | `UnitQuaternion<T>`: `from_euler_angles`, `slerp`/`try_slerp`, `to_rotation_matrix`, `from_axis_angle` [13] | Tidak | Tidak | `DQuat` [10] |
| Paralelisme | Tidak bawaan | `Par`, rayon default [8] | rayon opsional (asumsi) | Tidak |
| MSRV | Rust 1.89.0 [12] | Tidak diperiksa | Tidak diperiksa | Tidak diperiksa |

Catatan kritis:
- Jawaban pertanyaan "glam f32-focused?": tipe bawaan f32 (dan bool), tetapi tipe f64 tersedia dan dapat dimatikan untuk mempercepat kompilasi [10]. Jadi bukan f32 saja. Keterbatasannya adalah dimensi, bukan presisi.
- `nalgebra` menyediakan fitur konversi ke `glam` untuk beberapa versi [12], tidak diperlukan.
- Determinisme: tidak ada sumber yang menjamin hasil bit-identik antar mesin untuk pustaka mana pun. Hasil floating point bergantung pada urutan operasi, SIMD, dan FMA. `nalgebra` pada jalur skalar tanpa paralelisme internal menghasilkan urutan operasi tetap (asumsi, diverifikasi dengan test hash di CI pada target Windows). `faer` memakai paralelisme internal (`Par`) dan SIMD runtime [8]; perlu `Par::Seq` untuk determinisme (asumsi).
- Waktu kompilasi: tidak ada pengukuran terbuka yang saya baca; asumsi `nalgebra` berat karena generik (ukur sendiri dengan `cargo build --timings`).
- Ergonomi Kalman/RTS: dengan `nalgebra`, `SMatrix<f64, N, N>` mengizinkan `F * P * F.transpose() + Q` tanpa alokasi; update Joseph, `cholesky().solve()`. Asumsi dari pengetahuan umum API; verifikasi lewat prototipe.
- `ndarray-linalg` memaksa backend LAPACK (OpenBLAS atau MKL) [4]. MKL memakai Intel Simplified Software License, ini melanggar aturan "tanpa proprietary" bila dipilih [4]; OpenBLAS menambah build C/Fortran di Windows.

## Opsi

| Opsi | Kelebihan | Kekurangan |
|---|---|---|
| A. nalgebra saja | Satu dependensi untuk matriks, dekomposisi, kuaternion; ukuran tetap tanpa heap; murni Rust | Waktu kompilasi dan pesan error generik; lisensi Apache-2.0 saja (kompatibel dengan proyek, asumsi) |
| B. nalgebra + faer (batch besar) | faer cepat untuk matriks besar (mis. penyesuaian strip jika sistemnya besar) | Dua pustaka matriks; konversi; belum perlu |
| C. glam (rotasi) + pustaka lain | Kompilasi ringan | Tak ada matriks 15x15; harus gabung dengan nalgebra juga |
| D. ndarray + ndarray-linalg | Sudah dipakai luas untuk data | Backend LAPACK eksternal; tak cocok filter kecil |

## Rekomendasi

1. Pilih `nalgebra` (opsi A) untuk `ins`, `geo`, `gnss`: `SMatrix`/`SVector` f64 berukuran tetap untuk EKF (15 atau 21 state), `UnitQuaternion<f64>` untuk sikap, `Cholesky` untuk solusi dan pemeriksaan definit-positif.
2. Pakai `faer` hanya jika strip adjustment menghasilkan sistem normal besar (ribuan parameter); putuskan di ADR terpisah setelah ada angka (AGENTS.md §14: dependensi baru butuh persetujuan).
3. Jangan pakai `glam` atau `ndarray-linalg`.
4. Tulis satu modul tipe rotasi/frame bertipe di atas `nalgebra` (frame di tipe, bukan komentar, AGENTS.md §6).
5. Sebelum ADR final: prototipe EKF 15 state dan smoother RTS, ukur waktu kompilasi, uji determinisme (hash keluaran antar-run dan antar mesin), uji kasus tepi (matriks hampir singular, Cholesky gagal harus kembali sebagai `Result`, bukan panic).

## Pertanyaan terbuka

- Apakah `SMatrix<f64,21,21>` dengan operasi lengkap tetap nyaman tanpa overflow stack di debug (asumsi: ukuran ~3,5 KB, aman)?
- Apakah determinisme bit-identik antar mesin (SIMD berbeda) perlu dijamin, atau cukup antar-run pada mesin yang sama?
- Perlukah LDL (`LBLT`) untuk kovarians hampir singular (tersedia sejak 0.35.0 [12])?
- Waktu kompilasi nalgebra dalam CI Windows.
- Lisensi: konfirmasi Apache-2.0 saja kompatibel dengan lisensi proyek (ADR-007).
- MSRV 1.89.0 nalgebra memaksa Rust terbaru [12].

## Sumber

1. https://crates.io/api/v1/crates/nalgebra
2. https://crates.io/api/v1/crates/faer
3. https://crates.io/api/v1/crates/ndarray
4. https://docs.rs/crate/ndarray-linalg/latest
5. https://crates.io/api/v1/crates/glam
6. https://api.github.com/repos/dimforge/nalgebra/license
7. https://github.com/sarah-ek/faer-rs
8. https://docs.rs/faer/latest/faer/
9. https://docs.rs/nalgebra/latest/nalgebra/geometry/type.UnitQuaternion.html
10. https://docs.rs/glam/latest/glam/
11. https://nalgebra.rs/docs/user_guide/decompositions_and_lapack
12. https://raw.githubusercontent.com/dimforge/nalgebra/main/CHANGELOG.md
13. https://docs.rs/nalgebra/latest/nalgebra/geometry/type.UnitQuaternion.html (sama dengan 9)
