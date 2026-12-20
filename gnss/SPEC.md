# SPEC: rustation-gnss

## Tujuan
Menyambung aliran GPS1_RAW menjadi UBX, mengubahnya ke RINEX dengan `convbin`, membangkitkan konfigurasi `rnx2rtkp` dari struct bertipe, menjalankan PPK sebagai proses eksternal, dan membaca berkas `.pos`.

## API publik
Belum ada. API pertama ditambahkan bersama SPEC ini dalam PR yang sama (AGENTS.md §4).

## Invariant
- RTKLIB-EX 2.5.1 dipanggil sebagai proses eksternal dengan timeout; keberhasilan dinilai dari keluaran (berkas `.pos` ada, tidak kosong, epoch cocok), bukan exit code saja (ADR-002).
- SNR mask dimatikan otomatis bila RINEX tidak memuat observasi SNR.
- Pengaturan tervalidasi hanya berubah dengan persetujuan pemilik (AGENTS.md §14).

## Non-goals
- Menulis ulang algoritma PPK.
- FFI ke RTKLIB pada v0.1.

## Rujukan
ADR-002; `docs/research/rtklib.md`; `docs/research/rtklib-verifikasi.md`
