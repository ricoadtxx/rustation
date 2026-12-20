# Verifikasi RTKLIB-EX 2.5.1 (ADR-002)

- Tanggal: 2026-12-20
- Cakupan: unduh rilis, periksa isi dan hash, uji `convbin` UBX → RINEX pada sample1 dan sample2. Uji `rnx2rtkp` belum dilakukan.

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
1. Aliran GPS1_RAW (msg 31) dari `.sbg` disambung menjadi satu berkas, memakai opsi `--gps-raw` pada spike (`spike/parse-sbg`, commit `08adc3b`). Kedua berkas diawali `B5 62`, sinkronisasi UBX.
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

## Belum

- Uji `rnx2rtkp` dengan base RINEX, koordinat base, dan SNR mask, lalu catat persentase fix di jalur survei.
- Exit code `convbin` belum dicek terpisah. Keberhasilan dinilai dari keluaran berkas, sesuai ADR-002.
