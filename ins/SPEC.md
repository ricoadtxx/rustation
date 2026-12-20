# SPEC: rustation-ins

## Tujuan
Menggabungkan IMU 200 Hz dengan solusi PPK menjadi trajektori teroptimasi (filter maju + smoother RTS), lalu menulis SBET dan smrmsg.

## API publik
Belum ada. API pertama ditambahkan bersama SPEC ini dalam PR yang sama (AGENTS.md §4).

## Invariant
- Semua perhitungan `f64`, satuan SI, waktu bertipe GPST.
- Frame dan rotasi ditegakkan oleh tipe di atas `nalgebra` (ADR-004 A).
- Kegagalan numerik (mis. Cholesky gagal) dikembalikan sebagai `Result`.
- Hasil deterministik antar-run.

## Non-goals
- Desain filter final: ditunda ke awal v0.1 langkah 4 (ADR-004 B).
- Tightly coupled (v0.3).

## Rujukan
ADR-004; AGENTS.md §5, §6
