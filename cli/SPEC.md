# SPEC: rustation-cli

## Tujuan
Biner `rustation`: antarmuka baris perintah untuk seluruh alur, dari berkas mentah sampai LAS berwarna. Subcommand pertama (`info`) datang di v0.1 langkah 1.

## API publik
Biner `rustation`:
- `--version` / `-V`: mencetak `rustation <versi>` dan keluar dengan kode 0.
- `--help` / `-h`, atau tanpa argumen: mencetak usage dan keluar dengan kode 0.
- Argumen lain: mencetak galat dan usage ke stderr, lalu keluar dengan kode 2.

## Invariant
- `cli` hanya memanggil crate inti; tidak ada logika pemrosesan di sini.
- Kode keluar: 0 sukses, 2 pemakaian salah. Kode galat pemrosesan ditetapkan saat subcommand pertama ditambahkan.

## Non-goals
- Pustaka parsing argumen sebelum ada subcommand nyata.
- Teks pesan berbahasa Indonesia sebelum ADR bahasa UI (AGENTS.md §4).

## Rujukan
AGENTS.md §4, §9; ROADMAP.md v0.1 langkah 1
