# Proyeksi UTM: rumus, sumber, dan data uji

Riset untuk langkah 2.4b ([ADR-011](../adr/ADR-011-crs.md)). Kode: `geo/src/utm.rs`.

## Rumus

Transverse Mercator pada ellipsoid WGS84 (`a = 6378137 m`, `f = 1/298,257223563`), memakai deret Krüger orde 6 dalam flattening ketiga `n = f / (2 − f)`, seperti dijabarkan Karney (2011).

- **Jari-jari rektifikasi:** `A = a / (1 + n) · (1 + n²/4 + n⁴/64 + n⁶/256)`.
- **Maju:**
  1. Lintang konformal: `τ' = τ√(1 + σ²) − σ√(1 + τ²)`, dengan `τ = tan φ` dan `σ = sinh(e · atanh(e τ / √(1 + τ²)))`.
  2. `ξ' = atan2(τ', cos λ)` dan `η' = asinh(sin λ / √(τ'² + cos² λ))`.
  3. `ξ = ξ' + Σ αⱼ sin 2jξ' cosh 2jη'` dan `η = η' + Σ αⱼ cos 2jξ' sinh 2jη'`.
  4. `northing = k0 · A · ξ` dan `easting = k0 · A · η`.
- **Balik:**
  1. Deret yang sama dengan koefisien `βⱼ` memberi `ξ'` dan `η'`.
  2. `λ = atan2(sinh η', cos ξ')`.
  3. `τ` dicari dari `τ'` dengan 5 langkah Newton tetap, mulai dari `τ'/(1 − e²)`. Jumlah langkah tetap supaya hasil deterministik.
- **UTM:** `k0 = 0,9996`, meridian tengah `6·zona − 183°`, false easting 500 000 m, false northing 0 (utara) atau 10 000 000 m (selatan).

Koefisien `α₁..α₆` dan `β₁..β₆` diambil dari dokumentasi GeographicLib, bagian "Series approximation for transverse Mercator" (https://geographiclib.sourceforge.io/C++/doc/transversemercator.html), dipotong ke orde n⁶. Teks makalah Karney (arXiv:1002.1417) tidak terbaca saat riset, jadi koefisien belum dicocokkan langsung dengan makalah. Uji terhadap data acuan di bawah menutup risiko itu untuk suku sampai n⁴. Suku n⁵ dan n⁶ menyumbang kurang dari 1e-7 m, di bawah `TM_M`, sehingga nilai pastinya hanya dicocokkan dengan sumber, bukan oleh tes. Pengaruhnya ke koordinat juga di bawah batas itu.

## Data acuan

TMcoords.dat dibuat Karney dengan rumus Lee (1976) di Maxima, presisi 80 digit.
- Sumber: https://doi.org/10.5281/zenodo.32470.
- Lisensi: CC0 1.0.
- Isi: 287 000 baris, 34,4 MB, md5 `91b817eae34aef3cd8d67b5a4e8e798f`.
- Konvensi: WGS84, meridian tengah 0, `k0 = 0,9996`, tanpa false easting/northing.
- Kolom: lintang, bujur, x, y, konvergensi, skala.

Cuplikan di `tests/fixtures/tmcoords-subset.txt` berisi 303 baris. Pilihannya: dari 258 000 baris domain standar, ambil yang lintang ≥ 0 dan |bujur| ≤ 10°, lalu setiap baris ke-99 dari yang lolos. Lintang tercakup sampai 89,99998°. Belahan selatan diuji dengan mencerminkan setiap baris (TM ganjil terhadap lintang: y(−φ) = −y(φ)).

## Hasil (2026-12-22)

Galat maksimum terhadap 303 titik acuan, dengan batas `TM_M` = 1e-6 m:

| Arah | Komponen | Galat maksimum |
|---|---|---|
| Maju | x | 1,9e-9 m |
| Maju | y | 3,7e-9 m |
| Balik | lintang (× a) | 4,2e-9 m |
| Balik | bujur (× a cos φ) | 4,5e-10 m |

- **Newton:** setelah 1 langkah, selisih relatif terhadap 8 langkah sudah 2,8e-16. Setelah 2 langkah selisihnya 0, pada lintang −89° sampai 89°.
- **Kutub:** northing di kutub utara = k0 × seperempat meridian WGS84 (10 001 965,729 m) = 9 997 964,943 m.

## Belum dicakup

- Pengecualian zona Norwegia/Svalbard.
- Konvergensi meridian dan faktor skala titik (belum dibutuhkan).
- Domain diperluas Karney (lintang negatif dengan bujur mendekati 90°).
