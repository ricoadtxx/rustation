# ADR-000 — Strategi proyek dan perbedaan dari prototipe

- Status: diterima (2026-12-20)
- Tanggal: 2026-12-20
- Pengambil keputusan: pemilik

## Konteks

Prototipe Python `ys2las` (PyQt6, versi 0.0.1) sudah menjalankan seluruh alur dari data mentah YellowScan sampai LAS. Angka validasinya terhadap CloudStation cukup baik pada satu penerbangan (SBET median 0,8 cm, p95 2,0 cm). Meski begitu, banyak temuannya masih hipotesis yang hanya diuji pada satu penerbangan. Konvensi waktu dan frame hanya hidup di dokumen, dan validasinya berupa skrip ad hoc. Ringkasan lengkap: [prototipe-pelajaran.md](../research/prototipe-pelajaran.md).

AGENTS.md §1 sudah menetapkan bahwa RUSTATION adalah proyek Rust baru dari nol, prototipe hanya prior art, dan tidak ada target paritas. ADR ini mencatat keputusan itu beserta perbedaan konkretnya.

## Opsi

1. **Port prototipe ke Rust baris per baris.** Cepat mencapai fitur yang sama, tetapi ikut membawa hipotesis yang belum teruji dan struktur yang tidak ditegakkan tipe.
2. **Proyek Rust baru dengan desain sendiri, memakai pelajaran prototipe sebagai titik awal yang diukur ulang.**
3. **Teruskan prototipe Python.** Tidak menyelesaikan masalah distribusi (runtime Python di mesin pengguna), tipe waktu dan frame, dan determinisme.

## Keputusan yang diusulkan

Opsi 2. Perbedaan konkret dari prototipe:

1. **Bahasa dan distribusi**: Rust, satu executable Windows. Tidak ada runtime Python di mesin pengguna.
2. **Waktu bertipe**: satu tipe GPST di seluruh kode. Konversi jam sensor, UTC, dan EVENT_C hanya lewat satu modul ber-test, termasuk wrap timestamp u32 µs dan leap second.
3. **Frame bertipe**: kerangka sensor, badan, NED/ENU, ECEF, dan peta ditegakkan oleh tipe. Konvensi sudut dicatat di `docs/` dengan contoh numerik.
4. **Validasi sebagai kode**: crate `validate` membaca angka acuan dari `data/MANIFEST.md` dan menghasilkan laporan yang bisa diulang (ADR-006).
5. **Bertahap dengan baseline terukur**: irisan end-to-end pertama memakai EKF real-time dari `.sbg`. PPK, INS, strip adjustment, dan warna masing-masing harus mengalahkan langkah sebelumnya.
6. **Kalibrasi bisa ditimpa pengguna** per proyek atau per penerbangan. Kalibrasi yang dipakai tercatat di setiap laporan.
7. **Minimal dua penerbangan**: setiap konvensi dan default diuji pada sample1 (terbuka) dan sample2 (hutan).
8. **Galat bertipe tanpa panic**, plus property test dan fuzzing untuk semua parser.
9. **Determinisme dan toleransi terpusat**.
10. **Titik awal yang dipertahankan (diukur ulang, bukan paritas)**: RTKLIB sebagai proses eksternal, ephemeris dari rover, SNR mask L1 35 dB-Hz yang dimatikan bila RINEX tanpa SNR, boresight per beam, lever arm lidar dari `.profile`, dan offset titik acuan SBET.

Aturan clean-room untuk format: dokumentasi publik vendor (mis. dokumentasi protokol sbgECom) boleh dibaca. Kode sumber pustaka vendor tidak dibaca dan tidak disalin, termasuk pustaka sbgECom yang berlisensi MIT. Dokumen prototipe milik pemilik boleh dibaca; kode prototipe tidak disalin.

## Konsekuensi

- Fitur prototipe tidak otomatis masuk. Fitur hanya masuk lewat milestone di ROADMAP.md.
- Waktu awal lebih lama daripada port langsung, tetapi kesalahan waktu, frame, dan tanda sudut tertangkap oleh tipe dan test, bukan oleh pengamatan visual.
- Angka prototipe menjadi pembanding informatif saja. Ambang lulus berasal dari CloudStation dan GCP.

## Pertanyaan untuk pemilik

- Setujui atau ubah daftar perbedaan di atas (exit criterion Tahap 0 #2).
- Setujui aturan clean-room: kode pustaka sbgECom (MIT) tidak dibaca meskipun lisensinya mengizinkan.
