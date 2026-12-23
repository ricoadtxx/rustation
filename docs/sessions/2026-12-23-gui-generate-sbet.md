# 2026-12-23 GUI: Generate SBET seperti ys2las

- Tujuan: permintaan pemilik. Generate SBET harus seperti ys2las: pekerjaan sendiri per penerbangan, bukan langkah tersembunyi di "Proses".
- Selesai: ikon rel "Generate SBET" dan "Muat SBET...". Wizard Base, Payload, Ekspor. "Proses SBET" langsung jalan, hasil ke `<proyek>/sbet/<nama>`, lalu dipakai penerbangan itu.
- Selesai: menu penerbangan "Muat SBET...", "Pakai trajektori .sbg", "Buka laporan trajektori". Muat menolak cakupan di bawah 50%.
- Proyek lama dengan sumber `own` atau `file`, juga seluruh proyek, tetap jalan seperti dulu.
- Hilang: halaman Sumber dan Ringkasan, pengaturan trajektori untuk seluruh proyek.
- Tidak ada di pipeline, jadi tidak ditampilkan: payload diputar 180 derajat, lever arm manual, SBET referensi. Dua yang pertama menunggu keputusan pemilik (AGENTS §14).
- Review silang: Opus effort low (kuota Gemini 0%). 9 temuan, semua diperbaiki. Terpenting: penerbangan lain diam-diam memakai berkas base penerbangan pertama.
- Lanjutan (umpan balik pemilik): bar loading bergerak, persen untuk SBET dan pemuatan trajektori, halaman Base (Nama BM, dropdown, tinggi antena diketik dan dibandingkan dengan header, kalimat dikurangi), `.pos` dengan jalur non-ASCII terbaca. Review silang Opus (kuota Gemini 0%): 5 temuan, semua ditangani.
- Berikut: laporan SBET berupa PDF dengan susunan bagian seperti laporan YellowScan (branch `feat/cli-sbet-pdf`).
