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
