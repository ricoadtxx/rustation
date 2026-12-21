# Riset format `.hesai` (Hesai XT32M2X di YellowScan Qube 640)

## Ringkasan

Berkas `.hesai` adalah header YellowScan 389 B, lalu paket data titik Hesai XT32M2X (payload UDP 820 B) yang disimpan berurutan tanpa pemisah. Tata letak paket mengikuti manual publik Hesai dan sudah dicek pada kedua penerbangan sampel. Bagian header (tabel sudut) disimpulkan dari data, bukan dari dokumen.

Sumber utama: Hesai, "XT32M2X 32-Channel Mid-Range Mechanical Lidar User Manual", versi dokumen X03-en-260410, https://www.hesaitech.com/wp-content/uploads/2026/04/XT32M2X_User_Manual_X03-en-260410.pdf. Halaman di bawah mengacu pada nomor cetak manual. Teks diekstrak otomatis dari PDF. Beberapa simbol satuan (µ, °) hilang dalam ekstraksi; item yang bergantung pada simbol itu ditandai "asumsi". Kode SDK atau driver Hesai tidak dibaca (clean-room, AGENTS.md §1).

## Paket data titik (manual hlm. 40–47)

Manual: semua field multi-byte adalah unsigned little-endian. Payload: pre-header 6 + header 6 + body 780 + tail 24 + informasi tambahan 4 = 820 B.

| Offset | Ukuran | Field | Isi |
|---|---|---|---|
| 0 | 2 | SOP | `EE FF` |
| 2 | 1 | Versi protokol mayor | 0x06 |
| 3 | 1 | Versi protokol minor | 0x01 |
| 4 | 2 | Cadangan | |
| 6 | 1 | Jumlah channel | 0x20 (32) |
| 7 | 1 | Jumlah blok | 0x06 |
| 8 | 1 | First Block Return | cadangan |
| 9 | 1 | Satuan jarak | 0x05 (5 mm) |
| 10 | 1 | Jumlah return | maksimum return per channel (0x03) |
| 11 | 1 | Flag | bit 0: ada nomor urut UDP |
| 12 | 780 | Body | 6 blok × 130 B |
| 792 | 10 | Cadangan | |
| 802 | 1 | Mode return | tabel di bawah |
| 803 | 2 | Kecepatan motor | rpm |
| 805 | 6 | Tanggal dan jam | tahun − 1900, bulan, hari, jam, menit, detik; bagian detik utuh UTC |
| 811 | 4 | Pecahan detik | 0–999 999 (asumsi: µs; simbol hilang) |
| 815 | 1 | Info pabrik | 0x42 |
| 816 | 4 | Nomor urut UDP | 0–0xFFFFFFFF |

Blok (130 B): azimut u16 dalam 0,01°, lalu 32 × (jarak u16 × satuan jarak, reflektivitas u8, cadangan u8), channel 1 sampai 32. Reflektivitas bawaan linear 1% per hitungan.

Mode return (hlm. 44):

| Nilai | Mode | Blok 1–6 |
|---|---|---|
| 0x33 | Single First | F ×6 |
| 0x37 | Single Strongest | S ×6 |
| 0x38 | Single Last | L ×6 |
| 0x39 | Dual Last + Strongest | L S L S L S |
| 0x3B | Dual First + Last | F L F L F L |
| 0x3C | Dual First + Strongest | F S F S F S |
| 0x3D | Triple First + Last + Strongest | F L S F L S |

Pada mode dual atau triple, hasil satu putaran firing tersimpan di 2 atau 3 blok berurutan dengan azimut yang sama (kutipan manual).

## Waktu (manual App. B, hlm. 82–86)

- t0 = tanggal dan jam (UTC) + pecahan detik. Manual menyebut UTC dan tidak menyebut leap second GPS; konversi ke GPST adalah tugas kita.
- Sumber jam GNSS: tepi 1 Hz internal disejajarkan dengan PPS, tanggal dari NMEA. Sebelum lock pertama, jam berjalan dari UTC virtual (mis. 2000-01-01).
- Waktu mulai blok (asumsi µs):
  - single: blok N = t0 − 50 × (6 − N);
  - dual: blok 5–6 = t0, 3–4 = t0 − 50, 1–2 = t0 − 100;
  - triple: blok 4–6 = t0, 1–3 = t0 − 50.
- Offset firing channel (asumsi µs): t(n) = 5,632 + 2,888 × (n − 1) + 0,368 untuk channel 1–16, dan n − 17 untuk channel 17–32. Pengelompokan suku 0,368 tidak jelas dari ekstraksi. RUSTATION memakai 6,0 + 2,888 × ((n − 1) mod 16) µs. Selisih maksimumnya 0,368 µs, yaitu 0,0013° pada 600 rpm (2,3 mm pada 100 m): diabaikan.

## Sudut dan frame (manual §1.3, §1.4, §3.1.4, App. A)

- Sudut horizontal = azimut blok + offset horizontal channel + laju putar (°/s) × t(n). Laju putar dari field motor (rpm × 6 °/s).
- Sumbu Z = sumbu putar. Sumbu Y = 0°. Searah jarum jam dilihat dari atas bernilai positif. Elevasi 0° horizontal, positif ke atas. Arah sumbu X hanya ada di gambar dan belum terbaca (asumsi: tangan kanan). Konversi Kartesius diputuskan di `geo` (langkah 2).
- Elevasi desain: channel 1 = 19,5°, turun 1,3° per channel sampai channel 32 = −20,8°. Offset azimut desain 0°. Nilai akurat ada di berkas koreksi sudut per unit.
- Jarak ukur 0,5–300 m. Manual tidak mendefinisikan penanda titik tidak valid.

## Header YellowScan 389 B (dari data, tanpa dokumen)

- Byte 0–132: pembuka. Memuat dua deret teks (7 dan 16 karakter) yang kemungkinan model dan nomor seri. Dianggap sensitif: tidak dibaca parser, tidak dicetak, tidak di-log. Tabel sudut tersedia lewat getter untuk `geo`, tetapi nilainya tidak pernah dicetak.
- Byte 133–388: 32 × (elevasi i32, offset azimut i32) dalam milidrajat, channel 1 sampai 32. Bukti:
  - elevasi turun monoton dan berada ≤ 0,101° dari elevasi desain manual;
  - offset azimut |maks| 0,089°;
  - tabel identik di kedua penerbangan (unit yang sama).
- Nilai tabel tidak ditulis di repo (kalibrasi per unit).

## Verifikasi pada data (2026-12-20, probe agregat)

| | sample1 | sample2 |
|---|---|---|
| Paket | 8 436 881 | 9 875 265 |
| (ukuran − 389) mod 820 | 0 | 0 |
| SOP/versi/channel/blok/satuan | konstan, sesuai manual | sama |
| Mode return | 0x3D (triple) | 0x3D |
| Motor | 598–602 rpm | 598–602 rpm |
| Jarak antar-paket | 100 µs (99–101) | sama |
| Waktu mundur | 0 | 0 |
| Paket hilang (urutan UDP) | 0,534% | 0,363% |
| Azimut | 90,00–270,18° | 90,00–270,19° |
| Grup triple berazimut sama | 100% | 100% |
| Jarak 0 (tanpa return) | 66,2% | 72,1% |
| Jarak < 0,5 m | 0 | 0 |

Pola return triple (2 juta paket pertama per berkas):
- ketiga blok nol bersamaan atau terisi bersamaan; tidak pernah campuran;
- F = L = S pada ±98% firing yang punya return, jadi satu pantulan tertulis tiga kali;
- F = S ≠ L dan L = S ≠ F masing-masing di bawah 2%; ketiganya berbeda sangat jarang;
- Last tidak pernah lebih dekat dari First.

Waktu: paket Hesai mencakup 08:44:28–09:12:42 (sample1). UTC_TIME `.sbg` mencakup 08:44:19–09:12:48. Data ini belum bisa membedakan UTC dari GPST (selisih 18 s masih di dalam rentang). Manual menyebut UTC. Terjawab di langkah 2.4a: waktu paket adalah UTC (GPST = UTC + 18 s); dengan anggapan GPST, georeferensi antar-jalur tidak cocok untuk semua kandidat mounting ([georef-axis.md](georef-axis.md)).

## Keputusan desain (pemilik, 2026-12-20)

- Return unik per jarak mentah (u16, perbandingan eksak), dinomori menurut urutan jarak.
- Jarak minimum bawaan 0,5 m (jarak ukur minimum manual), berupa parameter. Nilai dituning terhadap CloudStation di langkah 2.
- Keluaran parser polar di frame sensor. Kartesius dan konvensi frame di `geo`.
