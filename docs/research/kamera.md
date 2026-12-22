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

Ini berbeda dari temuan prototipe (latensi 0,42 s, sudut kecil tidak diterapkan). Dengan sudut kecil diabaikan, data ini memuncak pada latensi lain yang mendekati nilai prototipe, tetapi skornya lebih rendah. Lihat "Degenerasi" di bawah.

## Metode

- Trajektori: SBET RUSTATION (PPK + INS). Titik lidar: hanya return tunggal, jarak > 10 m, `QUBE640_AXIS_MAP`, satu titik per sel 0,35 m.
- Foto: 6 pasang (12 foto). Tiap pasang dari jalur bersebelahan yang berlawanan arah (jarak antarjalur sekitar 61 m). Petak tanah radius 45 m, sekitar 51 ribu titik.
- **Skor A** (antar-sensor): korelasi reflektivitas lidar dengan luminansi foto, setelah rerata blok tanah dikurangi dari keduanya. Nilainya kecil (905 nm berbeda dari cahaya tampak), tetapi puncaknya tajam.
- **Skor B** (antar-foto): korelasi luminansi titik yang sama pada kedua foto sepasang, juga setelah rerata blok dikurangi.
- **A0**: korelasi peringkat tanpa pengurangan rerata. Tidak membawa informasi waktu (datar pada semua latensi), jadi tidak dipakai.
- Dua foto berurutan pada satu jalur bergeser bersama bila latensi salah, sehingga tidak dapat mengukur latensi. Karena itu B memakai jalur berlawanan.
- Tahap 1 (kasar: citra diperkecil 16x, blok 12 m, latensi −0,6 sampai 1,4 s langkah 0,05): semua 24 peta sumbu yang sumbu optiknya ke bawah, 4 cara memakai boresight, 2 tafsir `px`/`py` (32 hipotesis).
- Tahap 2 (halus: citra 4x, blok 3 m, langkah 0,01 s, jendela 0 sampai 0,8 s yang sama untuk semua): pemenang tahap 1 dengan beberapa tafsir sudut kecil.
- Fit bebas: 3 sudut di frame body dan latensi (penurunan koordinat pada A + B), lalu dibandingkan dengan tiap tafsir `.camera`.

Latensi puncak hipotesis yang kalah sengaja tidak ditulis: selisihnya terhadap pemenang bisa dipakai menghitung sudut kalibrasi.

## Tahap 1: hipotesis teratas (skor A / B pada latensi terbaik tiap hipotesis)

| Peta, `px`/`py`, boresight | sample1 | sample2 |
|---|---|---|
| 8, absolut, kecil dibalik | 0,066 / 0,752 | 0,041 / 0,587 |
| 8, absolut, diabaikan | 0,063 / 0,596 | 0,036 / 0,470 |
| 8, absolut, kecil apa adanya | 0,030 / 0,371 | 0,029 / 0,287 |
| terbaik di luar peta 8 absolut | B ≤ 0,09 | B ≤ 0,11 |

## Tahap 2: tafsir sudut kecil (skor puncak)

| Tafsir | A sample1 | B sample1 | A sample2 | B sample2 |
|---|---|---|---|---|
| diabaikan | 0,032 | 0,205 | 0,016 | 0,185 |
| body, tanda apa adanya | 0,011 | 0,098 | 0,008 | 0,078 |
| **body, tanda dibalik** | **0,053** | **0,377** | **0,034** | **0,264** |
| frame kamera, apa adanya | 0,005 | 0,069 | 0,009 | 0,044 |
| frame kamera, dibalik | 0,005 | 0,024 | 0,008 | 0,011 |
| sudut penuh di peta 8 | 0,004 | 0,014 | 0,004 | 0,012 |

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
| A, median / MAD (s) | 0,24 / 0,01 | 0,26 / 0,02 |
| B, median / MAD (s) | 0,23 / 0,00 | 0,25 / 0,01 |
| A, separuh foto lebih lambat / lebih cepat | 0,23 (16,1 m/s) / 0,25 (20,2 m/s) | 0,26 (17,5 m/s) / 0,26 (18,7 m/s) |

Beberapa foto tidak memberi puncak A yang jelas (korelasi sekitar 0,01 atau kurang); median dan MAD meredam pengaruhnya.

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

Pada kecepatan tanah tetap, galat pitch kamera menggeser titik sepanjang arah terbang seperti galat latensi. Kecepatan kedua arah berbeda (15 sampai 22 m/s pada `sample1`, 17 sampai 19 m/s pada `sample2`), sehingga keduanya terpisah sebagian.

Akibatnya ada optimum lokal kedua: fit yang dimulai dari "diabaikan" berhenti di latensi lain. Skornya lebih rendah: B 0,31 lawan 0,62 (`sample1`), dan A + B 0,31 lawan 0,37 (`sample2`; marginnya lebih kecil di sini).

Yang mendukung optimum 0,25 s: skor lebih tinggi pada kedua penerbangan, sudut hasil fit cocok dengan sudut `.camera` yang berdiri sendiri (termasuk roll dan yaw). Arti dan satuan `time-offset` di `.camera` belum terkonfirmasi.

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

## Pewarnaan di `process` (langkah 6b, 2026-12-22)

`sample1` penuh, build release, trajektori SBET, keluaran LAZ. Mesin 64 utas logis, sedang dipakai pekerjaan lain, jadi waktu hanya indikatif.

| | tanpa `--color` | dengan `--color` |
|---|---|---|
| waktu (s) | 924 | 1463 |
| memori puncak (MB) | 77 | 1787 |
| ukuran LAZ (MB) | 1172 | 1830 |

186 482 687 titik; 184 088 272 berwarna (98,7%), 2 394 415 tidak tercakup foto mana pun; 846 dari 846 foto terpakai.

**Cache.** Lidar menjangkau beberapa jalur ke tiap sisi. Simulasi LRU pada jendela 200 s (21 juta titik): cache 32 foto gagal 49 858 kali, 64 foto 824 kali, 192 foto 635 kali. Dipakai 64.

**Utas.** Versi pertama (satu utas) butuh 435 s untuk jendela 22 juta titik tanpa dekode sama sekali (termasuk georeferensi). Dengan matriks per foto, indeks per kelas kemiringan, dan utas paralel, jendela yang sama 166 s termasuk dekode. Dekode satu foto sekitar 0,1 s, sehingga dijalankan paralel.

**Cek geometri** (tes `cli/tests/color_data.rs`, trajektori EKF `.sbg`, akhir satu jalur, belokan, dan awal jalur berikut): korelasi luminansi foto dengan intensitas LAS setelah rerata blok 3 m dikurangi.

| Latensi (s) | sample1 | sample2 |
|---|---|---|
| 0,25 (bawaan) | 0,034 | 0,056 |
| −0,05 | −0,001 | −0,001 |
| 0,55 | −0,002 | 0,005 |

Belum dinilai: tampilan warna, oklusi (atap dan tajuk dapat mewarnai tanah di bawahnya), beda pencahayaan antar-foto, dan perbandingan dengan keluaran CloudStation.
