# Sesi 2026-12-22: 7c tema dan penampil 3D

- Tujuan: tema gelap dari desain pemilik, pembaca LAS/LAZ untuk tampilan, widget penampil.
- Selesai: `gui/src/style.rs`, `gui/src/viewer/`, `lasio::read_cloud`, contoh `gui/examples/viewer.rs`.
- Review silang (Opus low, Gemini 0%): 6 temuan, semua ditutup. Terpenting: ukuran di header rusak bisa menghabiskan memori; batas header salah membuat tampilan kosong.
- Ukur: berkas 179,5 juta titik, sisa 4,99 juta dalam 49 s dan 19,9 juta dalam 51 s, saat mesin sibuk.
- Keputusan: gradien tinggi viridis (CC0), bukan warna CloudStation; batas header tidak dipakai.
- Belum: dipasang ke aplikasi, berkas asli di layar, 5-20 juta titik di GPU lemah, interaksi mouse dan keyboard.
- Batas: semua titik tetap didekode; EVLR pertama di atas 64 MiB ditolak; GPU hilang tidak ditangani.
- Berikut: tata letak aplikasi (`feat/gui-shell`), lalu timeline per jalur.
