# Riset: RTKLIB untuk PPK (input ADR-002)

Tanggal riset: 2026-12-20. Setiap klaim memakai nomor sumber [n] ke daftar di bagian Sumber. "Asumsi" berarti tidak ada sumber yang dibuka.

## Ringkasan

- Dua kandidat: RTKLIB 2.4.3 resmi (tomojitakasu) dan fork rtklibexplorer (kini bernama RTKLIB-EX, dulu "demo5"). Fork ini jauh lebih aktif dan memang ditujukan untuk receiver murah u-blox.
- Keduanya berlisensi BSD 2-clause (versi sampai 2.4.1 GPLv3). Aman untuk proyek ini.
- Rekomendasi: pakai RTKLIB-EX (rtklibexplorer) dan panggil `convbin` dan `rnx2rtkp` sebagai proses eksternal (opsi a) pada v0.1. FFI ditunda.

## Temuan

### Aktivitas dan rilis

| Aspek | tomojitakasu/RTKLIB | rtklibexplorer/RTKLIB (RTKLIB-EX) |
|---|---|---|
| Cabang | `master` (commit terakhir 2018-01-30, "rtklib 2.4.2 p13") dan `rtklib_2.4.3` [4][5] | `main` [1] |
| Rilis terbaru | tidak ada rilis GitHub; tag `v2.4.3-b34`, `v2.4.3-b33`, `v2.4.2-p13` [6] | v2.5.1 (2026-06-22, bukan pre-release); sebelumnya v2.5.1_pre (2026-06-13), v2.5.0 (2025-07-20), b34L (2025-05-24) [2] |
| Aktivitas | `pushed_at` terakhir 2024-05-28 [7] | commit terakhir 2026-12-10 (NFREQ CONVBIN 4 ke 6) [3] |
| Aset rilis | -- | `RTKLIB_EX_2.5.1.zip` (rilis 2.5.1) [2] |
| Dasar | 2.4.3 b34 | "berbasis RTKLIB 2.4.3", disetel untuk receiver murah, terutama u-blox; mendukung 1, 2, 3 frekuensi [1] |

Catatan: isi zip rilis (apakah berisi `rnx2rtkp.exe` dan `convbin.exe`) belum saya buka. Asumsi: zip memuat biner Windows karena README menunjuk halaman Releases untuk biner Windows [1]. Verifikasi dengan mengunduh sebelum ADR final.

### Lisensi

- Teks lisensi rtklibexplorer: "The RTKLIB software package is distributed under the following BSD 2-clause license." Versi sebelum 2.4.1 berlisensi GPLv3. Paket menyertakan beberapa biner/pustaka pendamping untuk Windows yang tetap memakai lisensi aslinya [8].
- README tomojitakasu menyebut BSD 2-clause juga [9]. Berkas `license.txt` di URL master mengembalikan 404, dan GitHub tidak punya SPDX id untuk repo itu [7]. Karena itu teks lisensi tomojitakasu hanya terverifikasi dari README.
- Implikasi: boleh dibundel dalam installer asalkan pemberitahuan hak cipta dan disclaimer disertakan. Komponen pendamping Windows (GUI) tidak kita pakai. Bukan nasihat hukum.

### Build Windows

- Tersedia dua jalur resmi: proyek Embarcadero (C++ Builder) dan CMake (Windows/Linux). Linux via `make` per aplikasi konsol [1].
- `CMakeLists.txt` (rtklibexplorer): CMake minimum 3.16, bahasa C dan CXX, tidak menyebut MSVC atau MinGW secara eksplisit. Definisi global: `ENAGLO ENAQZS ENACMP ENAGAL ENAIRN NFREQ=3 NEXOBS=3 TRACE SVR_REUSEADDR`. Ada `add_subdirectory(src)` dan `app/consapp` [10].
- Asumsi: MSVC dan MinGW dapat membangun lewat CMake, belum saya uji.

### convbin (UBX ke RINEX)

Dari `convbin.c` rtklibexplorer [11]:
- Format input (`-r`): `rtcm2`, `rtcm3`, `nov`, `ubx` ("u-blox receivers (LEA-4T/5T/6T/7T/M8T/F9)"), `sbp`, `hemis`, `stq`, `javad`, `nvs`, `binex`, `rt17`, `sbf`, `unicore`, `rinex`. Format ditebak dari ekstensi jika `-r` kosong.
- Opsi relevan: `-od` (Doppler), `-os` (SNR), `-oi`, `-f freq`, `-v ver` (default RINEX 3.04), `-hc`.
- Yang tidak terverifikasi dari sumber: bahwa decoder `ubx` menangani pesan RAWX dan SFRBX. Daftar "LEA-4T/5T/6T/7T/M8T/F9" tidak menyebut nama pesan. Asumsi: RAWX/SFRBX didukung karena tipe M8T/F9 memakainya; harus diuji dengan data nyata (kaitan: UBX ke RINEX di `gnss/`).
- Receiver di Qube 240 dan format log (UBX atau lain) harus dipastikan dari `data/MANIFEST.md`, di luar lingkup riset ini.

### rnx2rtkp

Dari `rnx2rtkp.c` [12] dan `options.c` [13]:
- Pemakaian: `rnx2rtkp [option]... file file [...]` dengan RINEX OBS/NAV, SP3, CLK. File OBS pertama adalah rover, kedua adalah base. Maks 16 berkas.
- `-k file` memuat konfigurasi; opsi baris perintah menimpa. `-o file` keluaran (default stdout). `-m` elevation mask (default 15 derajat). `-p mode`. `-sys`.
- Opsi konfigurasi relevan (nama persis dari tabel `options.c`) [13]:

| Opsi | Nilai / catatan |
|---|---|
| `pos1-posmode` | 0:single 1:dgps 2:kinematic 3:static 4:static-start 5:movingbase 6:fixed 7:ppp-kine 8:ppp-static 9:ppp-fixed |
| `pos1-frequency` | 1:l1, 2:l1+l2, 3:l1+l2+l5, 4:l1+l2+l5+l6 |
| `pos1-elmask` | derajat |
| `pos1-snrmask_r`, `pos1-snrmask_b` | 0:off 1:on (rover, base) |
| `pos1-snrmask_L1`, `_L2`, `_L5`, `_L6` | tabel ambang per frekuensi (string, tanpa satuan di tabel) |
| `pos1-soltype` | 0:forward 1:backward 2:combined 3:combined-nophasereset |
| `pos1-navsys` | bitmask 1 GPS, 2 SBAS, 4 GLO, 8 GAL, 16 QZS, 32 BDS, 64 NavIC |
| `pos1-exclsats` | daftar PRN yang dikecualikan |
| `pos2-armode` | 0:off 1:continuous 2:instantaneous 3:fix-and-hold |
| `out-solformat` | 0:llh 1:xyz 2:enu 3:nmea |
| `out-outhead` | 0:off 1:on |

- SNR mask per frekuensi ada (L1/L2/L5/L6), sesuai kebutuhan data hutan di AGENTS.md §5. Format isi tabel SNR mask (elemen 9 sel per elevasi) tidak terbuka di sumber ini: asumsi, perlu baca manual.
- Keluaran `.pos`: format tergantung `out-solformat`; kolom persis dan waktu (GPST/UTC) tidak saya verifikasi (PDF manual 2.4.2 gagal diunduh karena sertifikat kedaluwarsa [14]). Asumsi: teks ASCII per epoch dengan header berawalan `%`; baca manual sebelum menulis parser `.pos`.
- Perilaku proses: galat dan exit code. Tanpa berkas input mencetak error dan `EXIT_FAILURE`; gagal memuat `-k` dan kegagalan `postpos` juga `EXIT_FAILURE`. Opsi tak dikenal memanggil `printhelp()` dan exit 0, jadi exit code 0 tidak menjamin sukses. Tanggal `-ts`/`-te` diurai `sscanf` tanpa cek, sehingga format salah diabaikan diam-diam [12].
- Keadaan global: `sysopts`, `prcopt_default`, `solopt_default`, dan fungsi `showmsg`, `settspan`, `settime` global; trace (`-x`) membuka berkas trace global [12].

### Pembungkus Rust yang ada

- Pencarian web tidak menemukan crate Rust pembungkus RTKLIB. Hasil terdekat: `swiftnav-sys` (pola bindgen untuk libswiftnav, bukan RTKLIB) dan pembungkus Python `pyrtklib`/`pyrtklib5`, yang mencatat RTKLIB banyak memakai efek samping fungsi sehingga sulit dibungkus [15]. Kesimpulan: tidak ada crate yang bisa dipakai ulang; periksa langsung crates.io sebelum memutuskan final (asumsi: pencarian tidak menyeluruh).

## Opsi integrasi

| | (a) Proses eksternal | (b) FFI via `cc`/`bindgen` |
|---|---|---|
| Isolasi global/thread | Penuh: tiap proses punya state sendiri; aman paralel antar-penerbangan | Global (`sysopts`, trace, dll.) [12]; satu pemanggilan per proses, atau mutex; berbahaya untuk paralelisme |
| Galat | Exit code + stderr; exit 0 tidak dapat dipercaya [12]; perlu parse log dan validasi keluaran | Kode kembali per fungsi, tetapi RTKLIB memakai `showmsg` global dan efek samping |
| Build | Cukup biner prebuilt atau build sekali di CI; tidak ada toolchain C di build aplikasi | Perlu compiler C di build kita, Windows (MSVC/MinGW) belum teruji; kode RTKLIB masuk workspace |
| Lisensi | BSD 2-clause; sertakan notice dengan biner | Sama; kode C terkompilasi ke dalam biner kita |
| Distribusi | Installer membawa `rnx2rtkp.exe`, `convbin.exe`, notice lisensi | Satu biner; tidak ada proses anak |
| Determinisme | Versi biner dikunci dan dicatat | Sama, tetapi trace/global dapat mengganggu |
| Kemampuan | Terbatas ke konfigurasi file dan keluaran `.pos` | Akses ke struktur internal (mis. SNR, per-satelit) |
| Kecepatan | Overhead proses dan I/O file; tidak relevan untuk PPK satu penerbangan | Tanpa overhead |

## Rekomendasi

1. Gunakan RTKLIB-EX (rtklibexplorer), rilis 2.5.1 atau lebih baru, bukan 2.4.3 resmi: yang resmi tidak punya rilis sejak 2018 pada `master` dan aktivitas terakhir 2024 [4][7], sedangkan RTKLIB-EX aktif sampai Desember 2026 dan disetel untuk u-blox [1][3].
2. Integrasi v0.1: proses eksternal (opsi a). Alasan: keadaan global dan penanganan galat yang rapuh di RTKLIB [12], build C di Windows yang belum teruji, dan kebutuhan hanya pada keluaran `.pos` dan RINEX. Bungkus dengan crate `gnss/`: buat konfigurasi `.conf` dari struct bertipe, jalankan proses dengan timeout, tangkap stderr, validasi bahwa `.pos` tidak kosong dan epoch cocok.
3. Kunci versi biner (hash SHA-256 dicatat di docs), sertakan `license.txt` dalam installer.
4. Tinjau ulang FFI hanya bila kita butuh data internal RTKLIB yang tidak keluar di `.pos`, misalnya tightly coupled di v0.3.
5. Eksekusi ADR-002 menunggu pengujian: (i) unduh zip 2.5.1, periksa isinya; (ii) jalankan `convbin` pada log UBX sampel; (iii) jalankan `rnx2rtkp` dengan SNR mask.

## Pertanyaan terbuka

- Apakah zip rilis berisi `rnx2rtkp.exe` dan `convbin.exe` Windows (CLI), atau hanya GUI?
- Apakah `convbin -r ubx` membaca RAWX/SFRBX dari log receiver Qube 240 yang sebenarnya?
- Format tabel `pos1-snrmask_L*` dan nilai optimal untuk hutan (diukur, bukan ditebak).
- Format kolom dan skala waktu `.pos`; perlukah `out-solformat=xyz` atau `llh`?
- Kebutuhan base station: sumber RINEX base dan dokumen kalibrasi antena.
- Bagaimana konfigurasi RTKLIB divalidasi (AGENTS.md §14: perubahan pengaturan tervalidasi butuh persetujuan).
- Apakah RTKLIB-EX masih memelihara CLI di cabang `main` bila proyek berfokus GUI (pantau).

## Sumber

1. https://github.com/rtklibexplorer/RTKLIB
2. https://api.github.com/repos/rtklibexplorer/RTKLIB/releases?per_page=4
3. https://api.github.com/repos/rtklibexplorer/RTKLIB/commits?per_page=1
4. https://api.github.com/repos/tomojitakasu/RTKLIB/branches/master
5. https://api.github.com/repos/tomojitakasu/RTKLIB/branches
6. https://api.github.com/repos/tomojitakasu/RTKLIB/tags
7. https://api.github.com/repos/tomojitakasu/RTKLIB
8. https://raw.githubusercontent.com/rtklibexplorer/RTKLIB/main/license.txt
9. https://github.com/tomojitakasu/RTKLIB
10. https://raw.githubusercontent.com/rtklibexplorer/RTKLIB/main/CMakeLists.txt
11. https://raw.githubusercontent.com/rtklibexplorer/RTKLIB/main/app/consapp/convbin/convbin.c
12. https://raw.githubusercontent.com/rtklibexplorer/RTKLIB/main/app/consapp/rnx2rtkp/rnx2rtkp.c
13. https://raw.githubusercontent.com/rtklibexplorer/RTKLIB/main/src/options.c
14. https://www.rtklib.com/prog/manual_2.4.2.pdf (gagal dibuka: sertifikat kedaluwarsa)
15. Hasil pencarian web "rust crate RTKLIB bindings rtklib-sys" (memuat https://pypi.org/project/pyrtklib5/ dan https://docs.rs/crate/swiftnav-sys/latest; halaman itu sendiri tidak saya buka)
