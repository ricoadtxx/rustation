# 2026-12-23: RINEX base bersama

- Tujuan: penerbangan tanpa RINEX base memakai berkas penerbangan lain di proyek yang sama (tiga penerbangan 18 November memakai satu berkas).
- Selesai: `AutoBase::Shared` di wizard Generate SBET. Syarat: tepat satu berkas, mencakup seluruh penerbangan, posisi header paling jauh 30 km. Jalur berkas dikirim sebagai `--base-obs` dan tidak disimpan (temuan review Gemini: berkas tersimpan akan dipakai untuk semua penerbangan saat wizard dibuka lagi).
- Keputusan: "Proses" tidak mencari di folder lain; beberapa berkas cocok = pengguna memilih.
- Kendala: SSD F: gagal menulis (event disk 51, Ntfs 50/140), normal lagi setelah restart; penyebab belum diketahui. 176 MB terakhir `.hesai` sample3 kosong, perlu disalin ulang dari sumber.
- Belum: PPK penerbangan 18 November dengan base bersama, tampilan wizard di jendela asli.
