# Verifikasi RTKLIB-EX 2.5.1 (ADR-002)

- Tanggal: 2026-12-20
- Cakupan: unduh rilis, periksa isi dan hash, uji `convbin` UBX → RINEX, dan uji PPK `rnx2rtkp` pada sample1 dan sample2.

## Rilis

| | Nilai |
|---|---|
| Tag | `v2.5.1` (rtklibexplorer/RTKLIB), terbit 2026-06-22, bukan pre-release |
| Aset | `RTKLIB_EX_2.5.1.zip`, 34 411 973 B, 56 berkas |
| SHA-256 zip | `0b20c940b1939b0701f0ee027daf5225221120dbff50c3f563f8705fd0b496f5` (cocok dengan digest yang dipublikasikan GitHub) |
| SHA-256 `convbin.exe` | `245647b373cdc95f369dac2187027b36fe7dd0e035c57e2d48582bfb72f75d0b` |
| SHA-256 `rnx2rtkp.exe` | `e3dcb3d7ebc57ed8fb3d48f6be2de70c0744b6ad56913846e4b303297a348926` |

Isi zip: CLI (`convbin.exe`, `rnx2rtkp.exe`, `pos2kml.exe`, `crx2rnx.exe`), aplikasi GUI RTKLIB, contoh konfigurasi (`f9p_ppk.conf`, `m8t_ppk.conf`, dll.), berkas antena `igs20_2353.atx`, dan `manual_demo5.pdf`.

**Zip tidak memuat berkas lisensi.** Karena itu arsip rilis RUSTATION harus menyertakan `license.txt` dari repo sumber rtklibexplorer pada tag yang sama (ADR-008).

## Uji `convbin`

Langkah:
1. Aliran GPS1_RAW (msg 31) dari `.sbg` disambung menjadi satu berkas, memakai opsi `--gps-raw` pada spike (`spike/parse-sbg`, commit `08adc3b`; branch kemudian dihapus, kode kini di `parse/src/sbg/`). Kedua berkas diawali `B5 62`, sinkronisasi UBX.
2. `convbin.exe -r ubx -v 3.04 -od -os -o <n>.obs -n <n>.nav <n>.ubx`

Hasil (hanya ringkasan; koordinat perkiraan di header tidak dicatat):

| | sample1 (terbuka) | sample2 (hutan) |
|---|---|---|
| Aliran UBX | 6 079 372 B | 6 930 724 B |
| Epoch observasi | 1711 | 1996 |
| Rentang (GPST) | 2026-11-26 08:44:36.399 → 09:13:06.400 | 2026-12-19 02:37:26.393 → 03:10:41.393 |
| Epoch ber-flag (≠ 0) | 0 | 0 |
| Rata-rata satelit per epoch | 46,6 | 47,4 |
| Satelit unik G/R/E/C/J/S | 14 / 10 / 12 / 8 / 4 / 3 | 13 / 10 / 12 / 9 / 4 / 3 |
| Record navigasi (rover) | 159 | 173 |

Jenis observasi (sama di kedua penerbangan, RINEX 3.04 Mixed):

| Sistem | Observasi |
|---|---|
| GPS | C1C L1C D1C S1C, C2X L2X D2X S2X |
| GLONASS | C1C L1C D1C S1C, C2C L2C D2C S2C |
| Galileo | C1X L1X D1X S1X, C7X L7X D7X S7X |
| BeiDou | C2I L2I D2I S2I, C7I L7I D7I S7I |
| QZSS | C1C L1C D1C S1C, C2X L2X D2X S2X |
| SBAS | C1C L1C D1C S1C |

## Kesimpulan

1. Rilis berisi biner CLI Windows yang dibutuhkan ADR-002. Hash dicatat di atas.
2. `convbin` RTKLIB-EX membaca UBX RAWX/SFRBX dari GPS1_RAW `.sbg` tanpa galat pada kedua penerbangan. Ini menjawab asumsi di [rtklib.md](rtklib.md).
3. Penerima rover dua frekuensi pada semua sistem utama. Observasi SNR (`S1x`, `S2x`/`S7x`) tersedia, sehingga SNR mask per frekuensi bisa dipakai.
4. Epoch rover jatuh di x.39–x.40 s, tidak di detik bulat. Karena itu PPK terhadap base 1 Hz (detik bulat) butuh interpolasi base (`misc-timeinterp`), seperti temuan prototipe.
5. Ephemeris tersedia dari rover sendiri (berkas `.nav`), tanpa nav base.

## Uji `rnx2rtkp` (PPK)

Konfigurasi dibangkitkan skrip dari contoh resmi `f9p_ppk.conf` di zip rilis, lalu diganti: `kinematic`, `l1+l2`, `combined`, elmask 15°, navsys 13 (GPS+GLO+GAL), `pos2-armode=continuous`, `pos2-gloarmode=off`, `misc-timeinterp=on`, ephemeris dari rover (`.nav` hasil `convbin`), antena base tanpa offset (0, 0, 0). Pengaturan ini titik awal dari prototipe dan belum disetujui sebagai "pengaturan tervalidasi" (AGENTS.md §14). `gloarmode=off` adalah pilihan sementara, karena dokumen prototipe tidak menyebut nilainya dengan jelas.

Posisi base:
- sample1: dari `koordinat_base.txt` (lintang, bujur, tinggi geodetic), dimasukkan skrip tanpa dicetak.
- sample2: dari header RINEX base (`ant2-postype=rinexhead`). Alasannya: `koordinat_base.txt` sample2 memuat tinggi **orthometric**, sedangkan RTKLIB butuh tinggi ellipsoid. Tanpa model geoid, nilainya tidak bisa dikonversi. Persentase fix tetap bisa dinilai, tetapi posisi absolut sample2 belum benar.

Dua varian per penerbangan: tanpa SNR mask, dan SNR mask L1 35 dB-Hz di rover dan base (L2 tanpa mask). Base kedua penerbangan memuat SNR, jadi mask tidak membuang semua satelit.

| | Epoch | Fix, tanpa mask | Fix, SNR L1 35 |
|---|---|---|---|
| sample1 (terbuka) | 1711 | 99,82% | 99,53% |
| sample2 (hutan) | 1996 | 90,03% | 97,24% |

Sisanya float (Q2). Tidak ada solusi single. Persentase dihitung atas semua epoch, termasuk saat di darat, karena segmentasi jalur survei belum ada.

Konsistensi antar-varian pada epoch yang fix di kedua varian (hanya selisih yang dihitung):

| | Epoch | \|dH\| p50 / p95 / maks | \|dU\| p50 / p95 / maks | Epoch \|dU\| > 10 cm |
|---|---|---|---|---|
| sample1 | 1703 | 0,02 / 0,22 / 1,27 cm | 0,03 / 0,37 / 4,18 cm | 0 |
| sample2 | 1756 | 0,23 / 3,37 / 155 cm | 0,43 / 4,86 / 267 cm | 38 |

Tafsiran:
1. `rnx2rtkp` berjalan pada kedua penerbangan dengan konfigurasi bertipe dan keluaran `.pos` lengkap (semua epoch rover).
2. sample1: fix hampir penuh, dan kedua varian cocok dalam orde milimeter. SNR mask tidak dibutuhkan, tetapi juga tidak merusak.
3. sample2: SNR mask menaikkan fix dari 90,0% ke 97,2%. Namun 38 epoch (2,2%) berbeda lebih dari 10 cm antar-varian, hingga 2,7 m vertikal. Artinya setidaknya satu varian punya fix yang salah. Varian mana yang benar harus dinilai terhadap SBET CloudStation (ADR-006).
4. Prototipe melaporkan fix 4,9% → 100% di jalur survei pada penerbangan hutan dengan base Stonex S850+ RINEX 3.04, sama dengan base sample2. Angka tanpa mask di sini jauh lebih tinggi (90%). Kemungkinan penyebabnya: metrik berbeda (semua epoch vs jalur survei), `gloarmode`, atau posisi base. Ini belum bisa dipastikan.

Pembaruan: `rustation ppk` kini menerima `--base-height orthometric --geoid-n sbg`. N diambil dari median `undulation_m` EKF_NAV di `.sbg` penerbangan (model geoid SBG di rover; base hanya beberapa km, selisih geoid dalam orde cm). Tes data sample2 memakai `koordinat_base.txt` resmi (tinggi orthometric) dengan opsi ini. Ketelitian N dari model SBG belum dibandingkan dengan model geoid resmi.

## Belum

- Persentase fix per jalur survei (butuh segmentasi, v0.1 langkah 3).
- Perbandingan dengan SBET CloudStation untuk menentukan fix yang benar di sample2.
- Tinggi ellipsoid base sample2 (atau undulasi geoid yang dipakai) dari pemilik.
- Exit code `convbin` dan `rnx2rtkp` belum diuji pada input yang salah. Keberhasilan dinilai dari keluaran berkas, sesuai ADR-002.

## Ulang lewat crate `gnss` (langkah 3a, 2026-12-22)

Rantai yang sama kini berjalan dari kode (`gnss/tests/ppk_data.rs`): `extract_ubx`, `convbin`, lalu `rnx2rtkp` dengan `PpkConfig::default()` (SNR mask L1 35), base `RinexHeader`, dan nav rover. Angka di bawah diukur dengan `rejionno=2`; sejak 2026-12-23 bawaannya 5, lihat `docs/sessions/2026-12-23-ppk-rejionno.md`.

| | Frame GPS1_RAW | Byte UBX | Epoch obs | Epoch `.pos` | Fix | Float |
|---|---|---|---|---|---|---|
| sample1 | 31 569 | 6 079 372 | 1711 | 1711 | 1703 (99,53%) | 8 |
| sample2 | 35 155 | 6 930 724 | 1996 | 1996 | 1941 (97,24%) | 55 |

- Fix % sama dengan uji manual di atas. sample1 kini memakai posisi base dari header RINEX, bukan dari `koordinat_base.txt`, dan fix %-nya tidak berubah. Posisi absolut hasil uji ini tetap tidak bermakna.
- `rnx2rtkp` membulatkan waktu epoch ke 0,1 s (RINEX x,393 s muncul sebagai x,400 s di `.pos`). Karena itu pengecekan rentang memakai toleransi `POS_SPAN_NS` = 100 ms.
- `rnx2rtkp` keluar dengan kode 0 walau gagal fatal (mis. "no position in rinex header"), dan `.pos` tidak ditulis. Tes `gnss/tests/rtklib_bin.rs` membuktikannya pada berkas sintetis.
- Di Windows, `rnx2rtkp` salah membaca jalur yang mencampur `\` dan `/`. Jalur dinormalkan sebelum dipanggil.

## Fix % per jalur survei (langkah 3b, 2026-12-22)

`rustation ppk` dengan `--base-llh` dari header RINEX base. Jalur survei diambil dari trajektori EKF (`geo::survey_lines`): kecepatan horizontal ≥ 3 m/s, heading dalam ±10° dari arah rata-rata, durasi ≥ 20 s.

| | Jalur | Fix seluruh epoch | Fix di jalur |
|---|---|---|---|
| sample1 | 19 | 99,53% | 99,93% |
| sample2 | 34 | 97,24% | 98,51% |

- sample1: semua jalur 100% kecuali satu (98,63%).
- sample2: semua jalur 100% kecuali jalur 6 (22,6 s, 65,22%) dan jalur 7 (75,4 s, 77,33%). Hampir semua epoch float penerbangan ini ada di dua jalur itu.
- Jumlah jalur belum dicocokkan dengan rencana terbang (menunggu pemilik).
- Prototipe melaporkan 100% di jalur survei untuk penerbangan hutan. Angka 98,51% di sini belum bisa dibandingkan langsung, karena definisi jalur dan pengaturannya berbeda. Kebenaran fix tetap menunggu SBET CloudStation.

## Tinggi antena base (2026-12-22)

`APPROX POSITION XYZ` di header RINEX base adalah penanda tanah; titik acuan antena (ARP) ada `ANTENNA: DELTA H/E/N` di atasnya (sample1: H = 2,0 m, cocok dengan laporan vendor). `ant2-antdele/n/u` di konfigurasi RTKLIB mengangkat posisi base ke ARP. Sebelumnya nilainya selalu 0, sehingga tinggi hasil sekitar 2 m terlalu rendah. `rustation ppk --base-ant-h` (bawaan `header`) memperbaikinya; angka fix % sesudah koreksi dicatat di PR.
