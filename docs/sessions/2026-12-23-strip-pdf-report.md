# 2026-12-23: laporan strip adjustment dalam PDF

- Tujuan: `process --adjust` menyimpan `<stem>_report.pdf`, susunan seperti laporan strip adjustment acuan, sama dengan atau tanpa GCP.
- Selesai: `report.rs` ditulis ulang; `pdf.rs` + pita judul bersama dan tabel berkepala kelompok; `geo::dz_stats` publik.
- GUI membuka dan menyimpan PDF; HTML lama tetap ditawarkan bila PDF tidak ada.
- Laporan lama yang terkunci menghentikan `process` di awal (`check_replaceable` dipakai bersama `sbet`).
- Koreksi tidak dicetak. Dz bertanda per strip di tiap GCP dibuang: selisih awal dan akhir memberi koreksi tinggi strip. Rekap per strip (rerata |dz|) dan dz per GCP dari semua strip tetap ada.
- stdout, LAS/LAZ, `_adjust.txt` tidak diubah.
- Skill: ponytail lite, caveman. Contoh sintetis diperiksa visual (3 halaman).
- Berikut: review silang, lalu pemilik mencoba PDF.
