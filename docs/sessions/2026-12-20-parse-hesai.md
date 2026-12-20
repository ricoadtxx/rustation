# 2026-12-20 parse-hesai

- Tujuan: v0.1 langkah 1.3, pembaca `.hesai` (Hesai XT32M2X).
- Riset: manual publik XT32M2X X03-en-260410 lewat subagen, tanpa kode SDK. Hasil di docs/research/hesai.md.
- Probe data (agregat): header 389 B + N×820 B; tabel sudut 32×(elev, az) mdeg di byte 133–388 (kalibrasi per unit, tidak dicetak); triple 0x3D; 600 rpm; azimut 90–270°; F=L=S ±98% firing; paket hilang 0,53%/0,36%.
- Keputusan pemilik: return unik per jarak, min range 0,5 m (parameter), keluaran polar di frame sensor.
- Selesai: `rustation_parse::hesai` (Packet, HesaiReader, AngleTable, returns), `GpsTime::from_utc`, fuzz target `hesai_packets`, CI fuzz 2×30 s.
- Data test (500k paket awal + 50k akhir): 0 paket rusak, maks 3 return/firing, putaran maju 100%, waktu dalam rentang `.sbg`. Debug 72 s, release 3 s.
- Review silang Sonnet: diterapkan test offset literal, checked_add waktu, tanggal mustahil dan azimut ≥ 360° jadi paket rusak, dok min_range dan UTC virtual pra-lock.
- Terbuka: UTC vs GPST Hesai baru terbukti di langkah 2 (georeferensi); arah sumbu X.
- Berikut: langkah 1.4 `parse::ys`.
