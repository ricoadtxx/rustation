# 2026-12-24: installer Windows

- Tujuan (pemilik): paket yang praktis dengan RTKLIB di dalamnya; pilih installer, bukan satu exe.
- Selesai: `dist/installer.iss`, `package.ps1` membuat zip dan installer, `smoke-installer.ps1`, `release.yml`, ADR-008, panduan.
- Keputusan: Inno Setup 6, per pengguna tanpa admin; zip tetap ada; teks installer Inggris (tidak ada bahasa Indonesia resmi).
- Uji lokal: pasang, jalankan `--version`, hapus, lulus; pendaftaran `.rstn` milik salinan lain tidak berubah. Ukuran 8,9 MB.
- Review silang: Opus low (kuota Gemini habis), 3 temuan diperbaiki, antara lain pemasangan bisa menghapus folder `rtklib` milik pengguna.
- Skill: ponytail lite, caveman. Belum dicek: tampilan wizard, Windows bersih, SmartScreen.
- Berikut: ikon program (exe belum punya ikon).
