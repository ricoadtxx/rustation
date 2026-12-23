# 2026-12-23 penampil 3D gabungan

- Tujuan: penampil 3D tampilkan semua penerbangan proyek sekaligus.
- Selesai: `viewer/clouds.rs` (daftar muat, tanpa GPU), `Project::drawn_flights` (zona dan urutan), uniform dan bind group per cloud, origin per cloud digeser `f64`, rentang warna bersama, trajektori lain redup.
- Keputusan: 5 juta titik = total, dibagi rata. Satu zona UTM saja. Ganti penerbangan sezona tidak geser kamera. Isolasi jalur sembunyikan penerbangan lain.
- Gerbang GUI: fmt, clippy bersih; test 180 + 23 lulus.
- Review Gemini: 3 temuan kecil diperbaiki (mode legenda saat isolasi, progres tanpa trajektori, cloud 0 titik); temuan zona keliru.
- Belum: uji di jendela asli dengan beberapa penerbangan (pemilik yang coba).
- Batas: beda tinggi antar penerbangan tidak dikoreksi; saat jatah berubah memori GPU sebentar lebih dari 5 juta titik.
- Berikut: ukur beda tinggi antar penerbangan (tunggu perintah pemilik).
