# Riset kamera: latensi foto dan konvensi proyeksi (v0.1 langkah 6a)

Diukur 2026-12-22 pada `sample1` (terbuka) dan `sample2` (hutan) dengan `camera/examples/latency_search.rs`. Dokumen ini tidak memuat nilai kalibrasi atau koordinat.

## Kesimpulan

Kedua penerbangan mendukung konvensi yang sama:

| Butir | Hasil terukur | Konstanta |
|---|---|---|
| Pasangan foto dan event | foto ke-i = EVENT_C ke-(i+1); 847/846 dan 989/988, tanpa bit overflow | `photo_times` |
| Peta sumbu | `AxisMap::ALL[8]`: kanan citra = +y body, bawah citra = arah terbang | `QUBE640_CAMERA_AXIS_MAP` |
| `px`, `py` | piksel absolut, bukan offset dari pusat | `PrincipalPoint::Absolute` |
| `f` | dalam piksel | |
| Sudut kecil boresight | dipakai, **tanda dibalik**, di frame body | `QUBE640_BORESIGHT` |
| Distorsi | diterapkan; `t1` pada suku `r² + 2x²`, `t2` pada `r² + 2y²` | |
| Latensi foto | 0,23 sampai 0,26 s | `DEFAULT_PHOTO_LATENCY_S` = 0,25 |

Ini berbeda dari temuan prototipe (latensi 0,42 s, sudut kecil tidak diterapkan). Dengan sudut kecil diabaikan, data ini juga memuncak di 0,38 sampai 0,41 s, tetapi skornya lebih rendah. Lihat "Degenerasi" di bawah.

## Metode

- Trajektori: SBET RUSTATION (PPK + INS). Titik lidar: hanya return tunggal, jarak > 10 m, `QUBE640_AXIS_MAP`, satu titik per sel 0,35 m.
- Foto: 6 pasang (12 foto). Tiap pasang dari jalur bersebelahan yang berlawanan arah (jarak antarjalur sekitar 61 m). Petak tanah radius 45 m, sekitar 51 ribu titik.
- **Skor A** (antar-sensor): korelasi reflektivitas lidar dengan luminansi foto, setelah rerata blok tanah dikurangi dari keduanya. Nilainya kecil (905 nm berbeda dari cahaya tampak), tetapi puncaknya tajam.
- **Skor B** (antar-foto): korelasi luminansi titik yang sama pada kedua foto sepasang, juga setelah rerata blok dikurangi.
- **A0**: korelasi peringkat tanpa pengurangan rerata. Tidak membawa informasi waktu (datar pada semua latensi), jadi tidak dipakai.
- Dua foto berurutan pada satu jalur bergeser bersama bila latensi salah, sehingga tidak dapat mengukur latensi. Karena itu B memakai jalur berlawanan.
- Tahap 1 (kasar: citra diperkecil 16x, blok 12 m, latensi −0,6 sampai 1,4 s langkah 0,05): semua 24 peta sumbu yang sumbu optiknya ke bawah, 4 cara memakai boresight, 2 tafsir `px`/`py` (32 hipotesis).
- Tahap 2 (halus: citra 4x, blok 3 m, langkah 0,01 s): pemenang tahap 1 dengan beberapa tafsir sudut kecil.
- Fit bebas: 3 sudut di frame body dan latensi (penurunan koordinat pada A + B), lalu dibandingkan dengan tiap tafsir `.camera`.

## Tahap 1: hipotesis teratas (skor A, B pada latensi terbaik)

| Peta, `px`/`py`, boresight | sample1 | sample2 |
|---|---|---|
| 8, absolut, kecil dibalik | 0,066 / 0,752 @ 0,25 | 0,041 / 0,587 @ 0,25 |
| 8, absolut, diabaikan | 0,063 / 0,596 @ 0,40 | 0,036 / 0,470 @ 0,40 |
| 8, absolut, kecil apa adanya | 0,030 / 0,371 @ 0,60 | 0,029 / 0,287 @ 0,55 |
| terbaik di luar peta 8 absolut | B ≤ 0,09 | B ≤ 0,11 |

## Tahap 2: tafsir sudut kecil (puncak, latensi s)

| Tafsir | A sample1 | B sample1 | A sample2 | B sample2 |
|---|---|---|---|---|
| diabaikan | 0,032 @ 0,40 | 0,205 @ 0,41 | 0,016 @ 0,39 | 0,185 @ 0,38 |
| body, tanda apa adanya | 0,011 @ 0,36 | 0,039 @ 0,41 | 0,008 @ 0,31 | 0,064 @ 0,41 |
| **body, tanda dibalik** | **0,053 @ 0,23** | **0,377 @ 0,23** | **0,034 @ 0,25** | **0,264 @ 0,25** |
| frame kamera, apa adanya | 0,002 @ 0,14 | 0,069 @ 0,39 | 0,006 @ 0,07 | 0,013 @ 0,12 |
| frame kamera, dibalik | 0,003 @ 0,23 | 0,010 @ 0,44 | 0,008 @ 0,20 | 0,001 @ 0,42 |
| sudut penuh di peta 8 | 0,004 @ 0,29 | 0,014 @ 0,39 | 0,004 @ 0,15 | 0,007 @ 0,28 |

## Kurva latensi (body, tanda dibalik)

| Latensi (s) | sample1 A | sample1 B | sample2 A | sample2 B |
|---|---|---|---|---|
| 0,15 | −0,001 | 0,000 | 0,004 | 0,029 |
| 0,20 | 0,022 | 0,057 | 0,005 | 0,045 |
| 0,22 | 0,045 | 0,224 | 0,014 | 0,105 |
| 0,23 | 0,053 | 0,377 | 0,020 | 0,160 |
| 0,24 | 0,052 | 0,369 | 0,028 | 0,236 |
| 0,25 | 0,046 | 0,253 | 0,034 | 0,264 |
| 0,26 | 0,034 | 0,165 | 0,034 | 0,184 |
| 0,28 | 0,014 | 0,086 | 0,014 | 0,084 |
| 0,30 | 0,008 | 0,052 | 0,001 | 0,042 |
| 0,40 | 0,002 | 0,014 | 0,003 | 0,005 |

Sebaran per foto (A) dan per pasang (B):

| | sample1 | sample2 |
|---|---|---|
| A, median / MAD (s) | 0,23 / 0,01 | 0,26 / 0,01 |
| B, median / MAD (s) | 0,23 / 0,00 | 0,25 / 0,01 |
| A, separuh foto lebih lambat / lebih cepat | 0,23 (16,1 m/s) / 0,24 (20,2 m/s) | 0,26 (17,5 m/s) / 0,26 (18,7 m/s) |

Satu pasang di `sample1` dan dua foto di `sample2` tidak memberi puncak A (korelasi sekitar 0,01 atau kurang, latensi 0,07 sampai 0,17 s).

## Fit bebas

| | sample1 | sample2 |
|---|---|---|
| latensi, semua pasang (s) | 0,263 | 0,248 |
| latensi, pasang genap / ganjil (s) | 0,245 / 0,238 | 0,258 / 0,250 |
| jarak ke "body, dibalik", semua / genap / ganjil | 0,21° / 0,41° / 0,10° | 0,14° / 0,12° / 0,20° |
| jarak fit genap ke fit ganjil | 0,50° | 0,18° |

Fit bebas jauh lebih dekat ke "body, dibalik" daripada ke "diabaikan" pada kedua penerbangan. Jarak ke "diabaikan" tidak ditulis karena kira-kira sama dengan besar sudut kalibrasi.

Sudut `.camera` yang ditransposkan (sebagai rotasi body ke kamera, digabung satu peta sumbu) sama dekatnya (0,14° sampai 0,20°). Keduanya sama pada orde pertama dan data ini tidak membedakannya.

## Degenerasi pitch dan latensi

Pada kecepatan tanah tetap, galat pitch kamera menggeser titik sepanjang arah terbang seperti galat latensi (1° kira-kira 0,09 s pada ketinggian dan kecepatan ini; perkiraan, bukan ukuran). Kecepatan kedua arah berbeda (15 sampai 22 m/s pada `sample1`, 17 sampai 19 m/s pada `sample2`), sehingga keduanya terpisah sebagian.

Akibatnya ada optimum lokal kedua: fit yang dimulai dari "diabaikan" berhenti di 0,385 s (`sample1`) dan 0,340 s (`sample2`). Skornya lebih rendah: B 0,31 lawan 0,62 (`sample1`), dan A + B 0,31 lawan 0,37 (`sample2`; marginnya lebih kecil di sini).

Yang mendukung optimum 0,25 s: skor lebih tinggi pada kedua penerbangan, sudut hasil fit cocok dengan sudut `.camera` yang berdiri sendiri (termasuk roll dan yaw), dan dekat dengan `time-offset` `.camera` bila satuannya µs (nilainya tidak ditulis di sini; satuannya belum terkonfirmasi).

## Ketelitian

- Gerak citra untuk 0,01 s latensi: median 4,2 px (`sample1`) dan 4,6 px (`sample2`).
- Lebar puncak 90% pada satu tafsir hanya sekitar 0,01 s, tetapi nilai antar-penerbangan dan antar-metode berbeda 0,23 sampai 0,26 s. Ketelitian yang jujur sekitar ±0,02 s, yaitu sekitar ±9 px atau ±0,4 m di tanah pada 18 m/s.
- Skor B maksimum 0,4 sampai 0,6 pada blok 3 m, bukan mendekati 1: sisa pergeseran, paralaks tajuk, dan beda pencahayaan belum dipisahkan.

## Belum diuji

- Lever arm kamera (efek cm sampai dm), skala `f`, peran `s` dan `a` (pada unit ini tidak teramati: piksel persegi tanpa skew memberi skor identik).
- Perbandingan warna dengan keluaran CloudStation atau dengan GCP.
- Unit kamera atau penerbangan lain. Kedua penerbangan memakai satu unit dan satu berkas kalibrasi.
- Urutan sudut kecil (perbedaan orde kedua).
- Pasangan foto dengan jalur sejajar searah, dan foto di belokan.
