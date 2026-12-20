# SPEC: rustation-parse

## Tujuan
Membaca `.sbg` (frame sbgECom), `.hesai` (header YellowScan + paket Hesai XT32M2X), `.ys` (TLV + salinan sbgECom), serta berkas kalibrasi `.profile` dan `.camera`, lalu mengubahnya menjadi tipe bertipe dengan satuan SI.

## API publik
Belum ada. API pertama ditambahkan bersama SPEC ini dalam PR yang sama (AGENTS.md §4).

## Invariant
- Pembacaan streaming; berkas 7 GB tidak dimuat utuh ke memori.
- Setiap galat menyebut berkas dan offset byte; tanpa `unwrap`, `expect`, atau panic di jalur data.
- Setiap byte masuk ke frame valid atau dihitung sebagai byte terlewat (format `.sbg` terbukti 100% frame pada data uji, lihat `docs/research/spike-sbg.md`).
- Layout pesan divalidasi dari panjang terukur, bukan hanya dokumentasi (EKF_EULER = 32 B pada firmware Qube 240).
- Property test dan fuzzing untuk setiap parser.

## Non-goals
- Menulis format sensor.
- Konversi waktu ke GPST di luar satu modul waktu yang ditentukan.

## Rujukan
AGENTS.md §4, §6; ADR-000; `docs/research/sbgecom.md`
