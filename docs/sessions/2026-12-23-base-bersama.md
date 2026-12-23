# 2026-12-23: RINEX base bersama

- Tujuan: penerbangan tanpa RINEX base memakai berkas penerbangan lain di proyek yang sama (sample3 dan sample4 memakai berkas di sample2).
- Selesai: `AutoBase::Shared` di wizard Generate SBET. Syarat: tepat satu berkas, mencakup seluruh penerbangan, posisi header paling jauh 30 km. Jalur berkas dikirim sebagai `--base-obs` dan tidak disimpan (temuan review Gemini: berkas tersimpan akan dipakai untuk semua penerbangan saat wizard dibuka lagi).
- Keputusan: "Proses" tidak mencari di folder lain; beberapa berkas cocok = pengguna memilih.
- Data: penerbangan hutan pindah dari `sample2` ke `sample6`; jalur tes, SPEC, dan MANIFEST disesuaikan. Laporan riset dan ADR lama tetap menyebut `sample2`.
- Kendala: SSD F: gagal menulis (event disk 51, Ntfs 50/140). Kerja dipindah ke klon di C:. Berkas `.hesai` sample3 mungkin rusak, perlu disalin ulang dari sumber.
- Belum: gerbang penuh dengan `data/` (menunggu cadangan pemilik), PPK sample3 dan sample4.
