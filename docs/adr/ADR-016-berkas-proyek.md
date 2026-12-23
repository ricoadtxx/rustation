# ADR-016 — Ekstensi berkas proyek `.rstn` dan asosiasi Windows per pengguna

- Status: diterima 2026-12-23
- Tanggal: 2026-12-23
- Pengambil keputusan: pemilik

## Konteks

Pemilik meminta berkas proyek punya ekstensi sendiri, dan klik ganda di Explorer langsung membuka proyek di RUSTATION. Sebelumnya berkasnya `rustation-project.yaml`. Aplikasi dibagikan sebagai zip tanpa pemasang (ADR-008).

## Keputusan

- Berkas proyek bernama `<nama proyek>.rstn`. Isinya YAML yang sama, versi format tidak berubah. `rustation-project.yaml` tetap dibaca dan tidak pernah dihapus.
- Aplikasi desktop mendaftarkan dirinya saat mulai, hanya untuk pengguna itu, tanpa hak admin, lewat `reg.exe` dari folder sistem. Tanpa dependensi baru. Nilai hanya ditulis bila berbeda, jadi folder aplikasi yang dipindah diperbaiki pada start berikutnya.
- Kunci yang ditulis, di bawah `HKCU\Software\Classes`:
  - `RUSTATION.Project` (nama ramah) dan `RUSTATION.Project\shell\open\command` = `"<exe>" "%1"`. Tanpa `DefaultIcon`, karena exe belum punya sumber daya ikon.
  - `.rstn\OpenWithProgids`, nilai `RUSTATION.Project`.
  - nilai bawaan `.rstn` = `RUSTATION.Project`, hanya bila belum ada bawaan di `HKCU` maupun `HKLM\Software\Classes` (keduanya dibaca sendiri, karena bawaan kosong di `HKCU` menutupi milik mesin di `HKCR`). Ekstensi tidak pernah diambil dari program lain. Bila sebuah kunci ada tetapi tidak bisa dibaca, tidak ada yang diubah.
- `RUSTATION_NO_FILE_TYPE` yang diisi mematikan pendaftaran (dipakai saat menguji biner).

## Cara membatalkan

Isi `RUSTATION_NO_FILE_TYPE` lebih dulu (bila tidak, kunci ditulis lagi pada start berikutnya), lalu hapus hanya milik aplikasi ini di Command Prompt:

```
reg delete HKCU\Software\Classes\RUSTATION.Project /f
reg delete HKCU\Software\Classes\.rstn\OpenWithProgids /v RUSTATION.Project /f
reg query HKCU\Software\Classes\.rstn /ve
```

Hanya bila perintah terakhir menampilkan `RUSTATION.Project`, hapus nilai bawaannya: `reg delete HKCU\Software\Classes\.rstn /ve /f`. Jangan hapus seluruh kunci `.rstn`: program lain bisa menyimpan nilainya di sana. Untuk membuka `.rstn` dengan program lain tanpa menghapus apa pun, pakai "Open with" lalu "Always use this app".

## Alternatif yang ditolak

- `.rst`: sudah dipakai dokumen reStructuredText.
- `.rustation`: menurut pemilik terlalu panjang.
- Pemasang (MSI atau sejenisnya) yang mendaftarkan ekstensi: distribusi saat ini zip.
- Crate untuk registry: beberapa perintah `reg.exe` sudah cukup.

Pencarian web pada 2026-12-23 tidak menemukan program yang memakai `.rstn`. Itu tidak membuktikan tidak ada.
