# Riset format `.ys` (YellowScan)

## Ringkasan

`.ys` adalah berkas milik YellowScan tanpa dokumentasi publik. Isinya berurutan:
1. pembuka 10 B;
2. header TLV (versi perangkat lunak, model, nomor seri, lever arm antena GNSS);
3. salinan aliran sbgECom dari INS yang sama dengan `.sbg`, diselingi record status lidar kecil.

Pipeline RUSTATION hanya membutuhkan lever arm antena GNSS dari berkas ini. IMU 200 Hz dan GNSS mentah untuk PPK tetap diambil dari `.sbg`.

Sumber:
- Probe agregat RUSTATION pada kedua penerbangan sampel (2026-12-20). Hanya struktur, offset, dan jumlah yang dicetak; nilai header tidak pernah dicetak.
- Dokumen prototipe `docs/formats.md` di folder `01. CLOUD STATION\code` (prior art, hanya dokumen; label status [T] terkonfirmasi, [H] hipotesis, [?] tidak diketahui dipertahankan).

## Struktur

| Bagian | Isi | Status |
|---|---|---|
| Pembuka | magic `YS-FILE\0` (8 B) + u16 LE = 1 (versi format, dugaan) | [T] nilai, [H] arti |
| Header | record `00 \| tag u8 \| len u16 LE \| nilai`, tag 0x00 sampai 0x1A | [T] |
| Body | frame sbgECom utuh diselingi record `01 \| tag u8 \| len u16 LE \| nilai` | [T] |

Hasil probe:

| | sample1 | sample2 |
|---|---|---|
| Item header (tag 0x00–0x1A) | 22 | 22 |
| Akhir header TLV (`body_offset`) | 393 | 393 |
| Frame sbgECom (CRC valid) | 379 502 | 440 266 |
| CRC gagal | 0 | 0 |
| Record `01 07` (10 B) di body | 1 696 | 1 981 |
| Byte terlewat oleh `sbg::FrameReader` dari `body_offset` | 16 960 = 10 × 1 696 | 19 810 = 10 × 1 981 |

Header TLV berakhir ketika byte berikutnya bukan 0x00. Body diawali satu (sample1) atau dua (sample2) record `01 07` sebelum frame sbgECom pertama (byte 403 dan 413).

## Tag header

Nilai tidak dicatat. Tag bertanda SENSITIF memuat nomor seri atau kalibrasi, dan tidak boleh dicetak, di-log, atau masuk ke repo.

| Tag | Panjang | Tipe | Dugaan isi (prototipe) | Status |
|---|---|---|---|---|
| 0x00 | 7 | ASCII | versi perangkat lunak akuisisi | [H] |
| 0x01 | 11 | ASCII | tanggal `YYYY-MM-DD` (bukan tanggal terbang) | [?] |
| 0x02 | 9 | ASCII | ID/serial sistem YellowScan, SENSITIF | [H] |
| 0x03 | 17 | ASCII | serial lidar (sama dengan header `.hesai`), SENSITIF | [T] |
| 0x04 | 10 | ASCII | serial unit SBG, SENSITIF | [H] |
| 0x05 | 14 | ASCII | model/konfigurasi INS | [H] |
| 0x06 | 20 | ASCII | versi hardware | [H] |
| 0x07 | 8 | ASCII | model lidar `XT32M2X` | [T] |
| 0x0C | 48 | 6 × f64 | 3 nilai lever arm antena GNSS (m), sama dengan `gnss1.leverArmPrimary` di `.json`, lalu 3 sudut kelipatan 90°. SENSITIF | [T] lever arm, [?] sudut |
| 0x11 | 15 | ASCII | versi firmware/OS | [H] |
| 0x12 | 15 | biner | memuat string model kamera internal | [H] |
| 0x17 | 1 | u8 | 10 (laju putar lidar 10 Hz?) | [?] |
| 0x08–0x0B, 0x0F, 0x10, 0x13, 0x16, 0x19, 0x1A | – | biner | belum diketahui | [?] |

## Body

- Untuk setiap pesan yang juga ada di `.sbg`, payload pada timestamp yang sama identik byte-per-byte (prototipe [T]; dicek ulang oleh tes data RUSTATION pada EKF_NAV).
- Ada IMU_DATA (msg 3, 58 B, 100 Hz). Tidak ada IMU_SHORT (msg 44) dan tidak ada GPS1_RAW (msg 31), jadi PPK tetap memakai `.sbg`.
- Record `01 07`: 6 B, sekitar 1 Hz, muncul tepat sesudah msg 45 menurut prototipe. Diduga 3 × u16 status/suhu lidar [H]. Artinya belum diketahui dan tidak dibutuhkan untuk georeferensi.

## Keputusan (pemilik, 2026-12-20)

- `parse::ys` hanya membaca header: inventaris tag (tag, panjang) tanpa nilai teks, dan lever arm antena GNSS bertipe dari tag 0x0C.
- Body dibaca dengan `sbg::FrameReader` mulai dari `body_offset`. Record `01 07` terhitung sebagai byte terlewat.
- Frame lever arm diasumsikan mengikuti konvensi `leverArmPrimary` SBG (frame badan IMU); dikonfirmasi di langkah 4 (INS). Tiga sudut tag 0x0C tidak dipakai.
