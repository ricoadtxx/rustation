# 2026-12-23 Berkas proyek .rstn

- Tujuan: permintaan pemilik. Proyek disimpan sebagai berkas sendiri yang terbuka di RUSTATION saat diklik dua kali.
- Keputusan pemilik: ekstensi `.rstn`. Ditolak: `.rst` (reStructuredText), `.rustation` (terlalu panjang). ADR-016.
- Selesai: simpan ke `<nama>.rstn`, `rustation-project.yaml` lama tetap terbuka dan tidak dihapus. Argumen `rustation-gui <berkas>`. "Buka proyek" memilih berkas. Berkas proyek bisa diseret.
- Selesai: pendaftaran per pengguna lewat `reg.exe` tiap mulai. Tidak merebut ekstensi dari program lain. `RUSTATION_NO_FILE_TYPE` mematikannya (wajib untuk uji).
- Review silang: Opus effort low (kuota Gemini 0%). 8 temuan, semua diperbaiki. Terpenting: berkas terkunci dulu jatuh ke yaml lama tanpa pesan.
- Batas diketahui: dua jendela pada proyek yang sama saling menimpa, simpanan terakhir menang.
- Belum diuji: klik dua kali di Explorer, tulis registry sungguhan, dialog berkas OS.
- Berikut: wizard Generate SBET per penerbangan (cabang feat/gui-generate-sbet, di atas ini).
