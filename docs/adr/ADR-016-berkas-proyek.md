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
  - nilai bawaan `.rstn` = `RUSTATION.Project`, hanya bila belum ada bawaan di `HKCU` maupun `HKCR`. Ekstensi tidak pernah diambil dari program lain.
- `RUSTATION_NO_FILE_TYPE` yang diisi mematikan pendaftaran (dipakai saat menguji biner).

## Cara membatalkan

Jalankan di Command Prompt, lalu jalankan aplikasi hanya dengan `RUSTATION_NO_FILE_TYPE` terisi (bila tidak, kunci ditulis lagi):

```
reg delete HKCU\Software\Classes\RUSTATION.Project /f
reg delete HKCU\Software\Classes\.rstn /f
```

Perintah kedua menghapus seluruh kunci `.rstn` milik pengguna itu; bila program lain juga memakainya, hapus hanya nilai `RUSTATION.Project` di `OpenWithProgids` dan nilai bawaannya. Untuk membuka `.rstn` dengan program lain tanpa menghapus apa pun, pakai "Open with" lalu "Always use this app".

## Alternatif yang ditolak

- `.rst`: sudah dipakai dokumen reStructuredText.
- `.rustation`: menurut pemilik terlalu panjang.
- Pemasang (MSI atau sejenisnya) yang mendaftarkan ekstensi: distribusi saat ini zip.
- Crate untuk registry: beberapa perintah `reg.exe` sudah cukup.

Pencarian web pada 2026-12-23 tidak menemukan program yang memakai `.rstn`. Itu tidak membuktikan tidak ada.
