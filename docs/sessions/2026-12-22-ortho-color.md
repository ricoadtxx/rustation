# Sesi 2026-12-22: 6c warna dari ortomosaik

- Tujuan: `process --ortho <berkas.tif>`, GeoTIFF yang muat di memori.
- Selesai: `camera::Orthomosaic` (skala + titik ikat atau matriks, PixelIsArea/Point, RGB/RGBA 8/16 bit, strip/tile, Deflate/LZW/JPEG), batas 4 GiB terdekode, ADR-014 (`tiff`, sudah ada di `Cargo.lock` lewat GUI).
- Keputusan: EPSG harus sama dengan zona keluaran, tanpa reprojeksi; skala piksel negatif ditolak (OGC dan GDAL menafsirkannya berbeda); toleransi baru `SINGULAR_REL`.
- Ukur: 20000 x 20000 RGB sintetis dibuka dalam 3,7-4,4 s, memori puncak 1149 MB.
- Tes data: 810 005 titik di jendela sample1, tidak ada warna salah, koordinat tidak berubah.
- Belum: ortomosaik asli dari perangkat lunak fotogrametri, BigTIFF, big-endian, mask internal.
- Berikut: 7d dialog sumber warna.
