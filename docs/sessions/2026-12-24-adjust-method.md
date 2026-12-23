# 2026-12-24: metode strip adjustment Robust dan Precise

- Tujuan (pemilik): metode di PDF satu kata; dua metode yang bisa dipilih, Robust dan Precise.
- Selesai: `geo::AdjustMethod`, CLI `--method`, `.ties` versi 2, dropdown di dialog strip adjustment, baris metode di hasil dan PDF.
- Keputusan: rumus Precise vendor tidak dipublikasikan, jadi rancangan sendiri (simpul tinggi tiap sekitar 10 s). Robust tetap bawaan dan angkanya tidak berubah (tes bit per bit, dicek juga pada solver lama).
- Data asli sample1: RMSE strip 0,112 m (Robust) dan 0,106 m (Precise); RMSE GCP 0,045 m dan 0,018 m. GCP ikut dipakai untuk ikatan tinggi.
- Review silang: Opus low (kuota Gemini habis), tanpa kesalahan, 2 catatan SPEC diperbaiki.
- Skill: ponytail lite, caveman. Belum dicek: jendela asli, Precise pada koridor dan beberapa penerbangan asli.
- Berikut: "Jalankan" pewarnaan untuk seluruh proyek, menunggu perintah pemilik.
