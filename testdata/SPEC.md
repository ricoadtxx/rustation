# SPEC: rustation-testdata

## Tujuan
Helper untuk test: menemukan berkas penerbangan sampel di luar git lewat `RUSTATION_DATA`. Hanya dipakai sebagai dev-dependency.

## API publik
- `data_file(rel: &str) -> Option<PathBuf>`: jalur `rel` di dalam `RUSTATION_DATA` bila berkasnya ada. `None` bila variabel tidak di-set atau berkas tidak ada, supaya test bisa dilewati.
- Bila `RUSTATION_REQUIRE_DATA=1` dan berkas tidak ada: panic dengan pesan yang menyebut jalur dan variabel.
- Konstanta `DATA_ENV` dan `REQUIRE_ENV`.

## Invariant
- Jalur relatif memakai nama folder di `data/` (`sample1/…`, `sample6/…`), tercatat di `data/MANIFEST.md`.
- Folder tidak dianggap berkas.
- Panic hanya terjadi di mode wajib; ini helper test, bukan jalur data.

## Non-goals
- Membaca atau menyalin isi data.
- Mengunduh data.

## Rujukan
AGENTS.md §9
