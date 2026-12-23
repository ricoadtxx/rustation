# 2026-12-23: halaman per satelit di laporan SBET

Tujuan: halaman mutu per satelit di `<stem>_sbet_report.pdf`.
Selesai: `cli/src/satellite_report.rs`; legenda terbungkus di bawah grafik (`pdf.rs`); data dari berkas status dan RINEX rover/base.
Keputusan: fixed hanya dihitung pada epoch `.pos` Fix; grafik jumlah satelit lama diganti (kembali ke `ns` bila berkas status tidak ada); SBAS/NavIC tidak dihitung; 80/150 bucket per kurva supaya ukuran tidak tumbuh dengan durasi.
Data nyata: sample1 42 halaman 4,5 MB, sample2 60 halaman 6,2 MB.
Gagal: tidak ada.
Skill: ponytail lite, caveman; tanpa dependensi baru.
Temuan review (5) diperbaiki: fixed butuh `$POS` stat fix + vsat per lintasan; `$SAT` hanya satelit lolos L1 (teks laporan/SPEC/panduan); `.stat` terkunci tidak menggagalkan, tidak dibaca (`PosSummary::status_fresh`, API publik baru); 36 gaya kurva; tow 604800 pindah minggu.
Berikut: rebase ke 469dc95, review silang, PR.
