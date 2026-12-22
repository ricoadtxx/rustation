# 2026-12-22 geo-adjust (5c) + deteksi jalur

- Tujuan: strip adjustment tanpa GCP, ikatan tinggi GCP opsional.
- Selesai: `geo::adjust` (TieCollector, Huber IRLS, Σa=0, prior), `process --adjust` dua pass, berkas `<stem>_adjust.txt` (tidak dicetak). Deteksi jalur kini hanya sejajar sumbu utama (PR #29): sample1 14 jalur = rencana terbang.
- Hasil sample1 14 jalur: strip 0,143 → 0,109 m, GCP 0,221 → 0,047 m (vendor akhir 0,075 / 0,048). Jalur 7–9 masih 0,15–0,17.
- Keputusan: model vertikal saja (yaw ditahan prior, shortcut); GCP sesudah ikatan bukan cek independen (keluaran `adjust_gcp_used`).
- Review Opus low (Gemini 0%): tau rentang nol dijaga, gcp_used ditambah; filter return tunggal GCP dilewati.
- Berikut: 5d laporan + proses ulang otomatis; lalu langkah 6.
