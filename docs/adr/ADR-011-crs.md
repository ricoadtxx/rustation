# ADR-011 — CRS keluaran: UTM WGS84 dengan Transverse Mercator sendiri

- Status: diterima (2026-12-22)
- Tanggal: 2026-12-22
- Pengambil keputusan: pemilik

## Konteks

Georeferensi (langkah 2.4a) menghasilkan koordinat ECEF. LAS 1.4 (langkah 2.5) butuh koordinat peta dalam satu CRS, ditambah WKT-nya. AGENTS.md §3 mewajibkan ADR CRS sebelum v0.2 selesai. Penerbangan uji ada di Indonesia, dan surveyor di sana umumnya bekerja di UTM per zona.

## Keputusan

- **CRS:** WGS 84 / UTM, yaitu EPSG:326zz (utara) atau EPSG:327zz (selatan).
- **Zona:** satu zona untuk seluruh penerbangan. Zona dihitung dari bujur pose tengah penerbangan (`floor((lon + 180) / 6) + 1`, bujur dibungkus ke [−180°, 180°)), dan belahan dari tanda lintangnya. API juga menerima zona pilihan pemanggil (`Utm::new`), supaya CLI di 2.5 bisa mengikuti zona proyek survei. Titik tidak pernah berganti zona di tengah penerbangan.
- **Tinggi:** tinggi ellipsoid WGS84, diteruskan apa adanya. Geoid dan tinggi ortometrik menyusul.
- **Proyeksi:** Transverse Mercator ditulis sendiri di `geo/src/utm.rs`, memakai deret Krüger orde 6 (Karney 2011). Koefisien diambil dari dokumentasi GeographicLib. Tidak ada dependensi baru.
- **WKT:** OGC WKT 1 dengan otoritas EPSG, dibuat oleh `Utm::wkt()`.
- **Akurasi:** diuji terhadap 303 titik cuplikan TMcoords.dat (Karney, CC0), dengan batas `TM_M` = 1e-6 m. Hasil terukur: lihat [crs-utm.md](../research/crs-utm.md).

## Alternatif yang ditolak

- **Crate `proj`:** pembungkus library C PROJ. Butuh PROJ terpasang atau dibangun dari sumber, sehingga build Windows dan distribusi lebih rumit. Kemampuannya (ribuan CRS, grid geoid) jauh melebihi kebutuhan v0.1.
- **Crate Rust murni lain (`proj4rs`, `geographiclib-rs`):** belum dievaluasi rinci (asumsi: tidak semuanya menyediakan TM dengan akurasi orde nanometer). Untuk satu proyeksi, rumus sekitar seratus baris yang diuji terhadap data acuan 80 digit lebih murah daripada dependensi baru beserta ADR-nya.

## Konsekuensi

- Pengecualian zona Norwegia/Svalbard tidak didukung (dicatat `shortcut:` di kode).
- CRS lain (misalnya TM-3 nasional atau datum lain) butuh ADR baru.
- Tinggi di LAS adalah tinggi ellipsoid sampai geoid ditambahkan. Ini harus dijelaskan di dokumen pengguna.
