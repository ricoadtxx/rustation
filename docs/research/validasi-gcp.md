# Validasi GCP sample1 (langkah 5a)

Diukur 2026-12-22 dengan `rustation process --trajectory <sbet> --gcp <file>` atas seluruh penerbangan sample1 (5 GCP, radius 0,5 m, minimal 5 titik; konstanta `geo::tolerance::GCP_RADIUS_M` dan `GCP_MIN_POINTS`, berstatus asumsi). dz = tinggi titik − tinggi GCP (ellipsoid), median titik dalam radius. Koordinat GCP tidak ditulis di sini.

| Trajektori | dz per GCP (m) | mean dz (m) | RMSE dz (m) |
|---|---|---|---|
| SBET kita (PPK + INS + RTS) | −0,179 / −0,213 / −0,198 / −0,237 / −0,267 | −0,219 | 0,221 |
| EKF real-time SBG | 0,239 / 2,227 / 1,768 / 1,008 / 2,274 | 1,503 | 1,693 |
| Vendor, sebelum strip adjustment (laporan) | 0,091–0,248 per strip | 0,174 | 0,185 |
| Vendor, sesudah strip adjustment dengan 1 GCP | — | 0,048 | 0,048 |

Per jalur (SBET): dz −0,15 sampai −0,44 m. Sebaran antar-GCP kecil (std sekitar 0,03 m), jadi galat didominasi bias tinggi tetap sekitar −0,22 m.

## Temuan
- Rantai PPK + INS + georeferensi kita setara vendor sebelum strip adjustment (RMSE 0,221 vs 0,185 m). EKF real-time tidak layak untuk survei (meleset sampai 2 m).
- Bias −0,22 m: penyebab belum diketahui. Kandidat: titik acuan trajektori (vendor memakai titik "Custom" dengan offset dari IMU), lever arm LiDAR terhadap IMU, tinggi antena base atau PCO antena (diabaikan), datum base. Ikatan tinggi GCP di 5c akan menghapusnya bila GCP ada; tanpa GCP bias ini tetap ada.
- Cara memisahkan kandidat: lever arm LiDAR (`.profile`) dan lever arm GNSS (`.ys`) harus berasal dari titik badan yang sama dengan konvensi FRD yang sama (belum dicek); PCO/PCV antena rover dan base (ANTEX) belum dipakai di konfigurasi RTKLIB, biasanya 0,05–0,15 m vertikal.
- Tanda dz vendor tidak tertulis di laporan, jadi belum bisa dipastikan apakah bias vendor searah.

## Tes
`cli/tests/gcp_data.rs` (diabaikan secara bawaan, sekitar 30 menit): `cargo test -p rustation-cli --release --test gcp_data -- --ignored`. Ambang: RMSE ≤ 1,5 × RMSE awal vendor dari MANIFEST.

## Selisih antar-strip sebelum koreksi (langkah 5b)

`process --strips`, sample1 dengan SBET kita, hanya return tunggal, sel 1 m, sel sah bila titik ≥ 5 dan std z ≤ 0,10 m (konstanta `geo::tolerance::STRIP_*`, asumsi). dz = selisih tinggi rata-rata dua jalur di sel yang sama.

| | pasangan sel | mean abs dz (m) | std abs dz (m) | RMSE (m) |
|---|---|---|---|---|
| Kita (19 jalur) | 518 401 | 0,052 | 0,133 | 0,142 |
| Vendor awal (14 strip, metode Robust) | — | 0,073 | 0,059 | 0,094 |

- Mean kita lebih kecil daripada vendor, tetapi RMSE lebih besar karena ekor berat (std > mean). Metode vendor tidak sama (sel, pembobotan robust), jadi perbandingan ini kasar.
- RMSE per jalur 0,086–0,269 m. Terburuk: jalur 2–4 (sedikit pasangan, kemungkinan jalur belok atau transit yang tidak dihitung vendor) dan 11–14 (0,20–0,23 m, kemungkinan pola sistematis yang menjadi sasaran boresight di 5c).
- Memori puncak `process` dengan `--strips` sekitar 1,27 GB (sampel tiap 20 s).
- Tes belum memasang ambang untuk angka sebelum koreksi; ambang dipasang pada hasil sesudah koreksi di 5c.

## Strip adjustment (langkah 5c)

`process --adjust --strips --gcp --trajectory`, sample1, 14 jalur (deteksi jalur sejajar sumbu utama), dua pass. Model: koreksi boresight δ (roll, pitch, yaw) di frame badan + offset dan drift tinggi per jalur, kuadrat terkecil Huber IRLS 3 iterasi, Σ offset = 0, prior lemah; ikatan tinggi ke GCP (median, semua GCP dipakai). Nilai koreksi hanya ditulis ke `<stem>_adjust.txt`, tidak dicetak.

| | sebelum | sesudah | vendor awal → akhir |
|---|---|---|---|
| RMSE strip (m) | 0,143 | 0,109 | 0,094 → 0,075 |
| mean / std abs dz strip (m) | 0,049 / 0,135 | 0,040 / 0,102 | 0,073 / 0,059 → 0,058 / 0,047 |
| RMSE GCP (m) | 0,221 | 0,047 | 0,185 → 0,048 |
| dz per GCP sesudah (m) | | −0,070 / −0,068 / 0,000 / 0,024 / 0,030 | |

- 94 484 pengamatan, sigma robust 0,061 m. Waktu `process` dua pass sekitar 30 menit.
- RMSE strip per jalur sesudah 0,071–0,170 m (sebelum 0,084–0,227). Jalur 7–9 tetap terburuk (0,15–0,17 m): sisa galat sistematis yang tidak tertangkap model.
- RMSE GCP sesudah ikatan tidak independen: offset dihitung dari kelima GCP yang sama, jadi angka itu mengukur sebaran antar-GCP (vendor memakai 1 GCP).
- Sebelum dan sesudah tidak dihitung pada sel yang sama: sesudah koreksi lebih banyak sel lolos saring std (467 ribu → 1,53 juta pasangan).
- Batas model: hanya efek vertikal; yaw praktis tidak teramati dan ditahan prior. Peningkatan berikut: bidang per sel (efek horizontal, yaw) bila jalur 7–9 perlu diperbaiki.
- `--apply-adjust` dengan koreksi tersimpan memberi RMSE strip 0,109 m dan GCP 0,047 m, sama dengan `--adjust`, dalam 940 s (dua lintasan: 1683 s).
- Ambang tes (`cli/tests/gcp_data.rs`, diabaikan bawaan): strip sesudah < sebelum, strip ≤ 1,5 × vendor akhir, GCP ≤ 1,5 × vendor akhir.

## Penelusuran bias tinggi −0,22 m (2026-12-22, belum terpecahkan)

Dibandingkan lewat skrip yang hanya mencetak norma, kecocokan, dan sisa bias:
- JSON misi memuat `settings.imu.refPoint` = `custom` dan `settings.imu.customRefPoint` (sama di kedua penerbangan). Nilainya sama dengan "Reference Point Offset" di laporan SBET vendor. Pipeline kita belum memakainya.
- Di laporan vendor lever arm antena yang dipakai nol, sedangkan JSON misi dan `.ys` memuat lever arm antena yang tidak nol. Arti fisiknya belum jelas.
- Menggeser titik acuan LiDAR dengan `customRefPoint` hanya mengecilkan sebagian bias, tidak menghapusnya. Tidak ada kombinasi ±lever arm dan ±`customRefPoint` yang sekaligus menghapus bias dan cocok dengan jarak yang dicatat prototipe.
- Bias awal vendor pada GCP yang sama 0,174 m (tanda tidak tertulis), jadi sebagian bias mungkin berasal dari base atau GCP, bukan dari rantai kita.

Keputusan: frame dan lever arm tidak diubah berdasarkan satu angka bias. Bukti yang bisa memutuskan: SBET per epoch dari CloudStation, atau pergeseran horizontal antar-jalur berlawanan arah. Sampai itu ada, penerbangan tanpa GCP (sample2) bisa menyimpan bias tinggi sekitar 0,2 m; pengguna perlu GCP untuk tinggi absolut.

## Metode Robust dan Precise (2026-12-24)

`process --adjust --method <metode> --strips --gcp --trajectory`, sample1, SBET sendiri, 14 jalur, 94 649 pengamatan. `Precise` adalah rancangan sendiri (koreksi tinggi linear per potongan tiap sekitar 10 s di dalam jalur), bukan metode vendor.

| | Strip mean abs dz (m) | Strip RMSE (m) | GCP mean dz (m) | GCP RMSE (m) |
|---|---|---|---|---|
| Sebelum | 0,049 | 0,145 | tidak dicatat | 0,221 |
| Robust | 0,040 | 0,112 | -0,016 | 0,045 |
| Precise | 0,039 | 0,106 | -0,003 | 0,018 |

- Kelima GCP dipakai untuk ikatan tinggi, jadi RMSE GCP mengukur sebaran antar-GCP, bukan akurasi independen.
- Baru satu penerbangan dengan 5 GCP. Precise belum diuji pada koridor dengan jalur sedikit, yaitu kegunaan utamanya. Jarak simpul 10 s dan kedua prior masih asumsi.
- Waktu tiap jalan sekitar 8,5 menit, dengan dua jalan dan gerbang tes bersamaan.
