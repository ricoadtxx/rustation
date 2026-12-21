# ADR-002 — Integrasi RTKLIB untuk PPK

- Status: diterima (2026-12-20). Verifikasi: rilis, `convbin`, dan `rnx2rtkp` berjalan pada kedua penerbangan ([rtklib-verifikasi.md](../research/rtklib-verifikasi.md)); kebenaran fix sample2 menunggu SBET CloudStation
- Tanggal: 2026-12-20
- Pengambil keputusan: pemilik

## Konteks

PPK tidak ditulis ulang. RTKLIB dibungkus (AGENTS.md §3, §5). Yang perlu diputuskan: distribusi RTKLIB mana yang dipakai, dan bagaimana memanggilnya dari Rust. Riset: [rtklib.md](../research/rtklib.md).

Fakta utama:
- RTKLIB resmi (tomojitakasu): commit terakhir di `master` 2018, aktivitas terakhir 2024, tanpa rilis GitHub.
- Fork rtklibexplorer (RTKLIB-EX, dulu demo5): rilis 2.5.1 (2026-06-22), commit terakhir 2026-12-10, disetel untuk receiver u-blox.
- Keduanya berlisensi BSD 2-clause. Versi sampai 2.4.1 memakai GPLv3.
- RTKLIB memakai keadaan global (`sysopts`, trace). Exit code `rnx2rtkp` tidak bisa dipercaya: opsi tak dikenal tetap keluar dengan 0.
- Belum ada crate Rust pembungkus RTKLIB yang ditemukan.
- Prototipe sudah memakai RTKLIB_EX 2.5.1 (`convbin`, `rnx2rtkp`) sebagai proses eksternal yang dibundel di rilis Windows. Di sana `convbin` berhasil mengubah UBX RAWX/SFRBX dari `.sbg` menjadi RINEX ([prototipe-pelajaran.md](../research/prototipe-pelajaran.md)).

## Opsi

| | Proses eksternal | FFI (`cc`/`bindgen`) |
|---|---|---|
| Isolasi | Penuh, aman diparalelkan antar-penerbangan | Keadaan global; butuh mutex atau satu proses per pemanggilan |
| Build | Biner prebuilt; tidak butuh compiler C | Compiler C di build kita; build MSVC belum teruji |
| Galat | Exit code + stderr, ditambah validasi keluaran | Kode kembali, tetapi efek samping global |
| Data | Hanya `.pos`/RINEX | Akses struktur internal |

## Keputusan yang diusulkan

1. **Distribusi**: RTKLIB-EX (rtklibexplorer) 2.5.1. Versi dan hash SHA-256 biner dicatat di repo.
2. **Integrasi v0.1**: proses eksternal (`convbin`, `rnx2rtkp`), dibungkus crate `gnss`:
   - berkas konfigurasi `.conf` dibangkitkan dari struct bertipe dan diberi versi;
   - proses dijalankan dengan timeout, stderr ditangkap;
   - keberhasilan dinilai dari keluaran (berkas `.pos` ada, tidak kosong, rentang epoch cocok), bukan dari exit code saja;
   - lokasi biner dibaca dari config, dengan cadangan folder di samping executable.
3. **FFI ditinjau ulang** hanya bila tightly coupled (v0.3) butuh data internal RTKLIB.
4. Pengaturan PPK awal diambil dari prototipe dan wajib diukur ulang pada sample1 dan sample2. Setiap perubahan pengaturan yang tervalidasi butuh persetujuan pemilik (AGENTS.md §14).

## Lokasi biner dan CI

- `Rtklib::locate()` membaca folder dari env `RUSTATION_RTKLIB`; bila tidak diset, folder `rtklib/` di samping executable. Folder harus memuat `convbin` dan `rnx2rtkp` (akhiran `.exe` di Windows). Env yang diset tetapi salah adalah galat, tanpa cadangan.
- CI Windows mengunduh `RTKLIB_EX_2.5.1.zip` dari rilis `v2.5.1`, memeriksa SHA-256 (`0b20c940...b496f5`), mengekstrak dua exe ke folder sementara, lalu mengisi `RUSTATION_RTKLIB` dan `RUSTATION_REQUIRE_RTKLIB=1`. Tes yang butuh RTKLIB dilewati bila biner tak ada, kecuali `RUSTATION_REQUIRE_RTKLIB=1`. OS lain tidak mengunduh (biner hanya untuk Windows).
- Catatan dari pemakaian nyata: `rnx2rtkp` membulatkan waktu epoch ke 0,1 s (RINEX x.393 s menjadi `.pos` x.400 s), dan salah membaca path campuran `\` dan `/` di Windows, jadi crate `gnss` menormalkan pemisah path sebelum memanggil tool.

## Konsekuensi

- Rilis Windows membawa `convbin.exe`, `rnx2rtkp.exe`, dan notice lisensi BSD-2 (ADR-008).
- Ada overhead berkas sementara dan proses. Untuk satu penerbangan, overhead ini tidak berarti.
- Parser `.pos` dan penulis `.conf` harus ditulis dan diuji. Format kolom `.pos` dan tabel SNR mask diverifikasi dari keluaran nyata.

## Verifikasi sebelum diterima

- Unduh `RTKLIB_EX_2.5.1.zip`, pastikan isinya biner CLI Windows, dan catat hash-nya.
- Jalankan `convbin` pada GPS1_RAW sample1 dan `rnx2rtkp` dengan SNR mask, lalu catat fix %. Prototipe pernah melakukannya, tetapi RUSTATION perlu mencatat ulang.

## Pertanyaan untuk pemilik

- Setuju RTKLIB-EX dan proses eksternal untuk v0.1?
