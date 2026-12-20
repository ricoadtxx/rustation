# Riset berkas kalibrasi YellowScan (`.profile`, `.camera`)

## Ringkasan

Kalibrasi LiDAR (`<serial>_Onboard_calibration.profile`) dan kamera bawaan (`<serial>_Embedded_calibration.camera`) berformat YAML. Keduanya sensitif:
- nama berkas dan isinya memuat nomor seri;
- nilai kalibrasi tidak boleh dicetak, di-log, atau masuk ke repo.

Dokumen ini hanya mencatat struktur kunci dan tipe, tanpa nilai.

Sumber:
- Probe struktur RUSTATION (2026-12-20): YAML dimuat lalu hanya nama kunci, tipe, dan panjang yang dicetak.
- Dokumen prototipe `docs/formats.md` di folder `01. CLOUD STATION\code` (prior art, hanya dokumen), untuk konvensi sudut. Label status: [T] terkonfirmasi, [H] hipotesis, [?] tidak diketahui.

## `.profile` (4 165 B)

```
scanner-type: str            # SENSITIF? (jenis pemindai)
name: str
serial-number: str           # SENSITIF
calibration-date: date
calibration:
  selected: str              # "mounting-parameters" atau "mounting-parameters-per-beam"
  mounting-parameters:       # global
    boresights: [f, f, f]
    lever-arms: [f, f, f]
  mounting-parameters-per-beam:
    0..31:                   # 32 beam
      boresights: [f, f, f]
      lever-arms: [f, f, f]
```

- Beam k = channel Hesai k + 1 (32 channel XT32M2X). [T prototipe]
- Boresight = [roll, pitch, heading] dalam derajat; lever arm = [x, y, z] dalam meter. Keduanya cocok dengan tampilan Settings → LiDAR CloudStation. [T prototipe]
- `selected` = set yang dipakai CloudStation. Pada data uji nilainya set per beam. [T prototipe]
- Prototipe juga menguji urutan rotasi: per beam, Euler XYZ, tanda +, frame badan memberi residu antarjalur terkecil. [H] Konvensi rotasi diputuskan di `geo` (langkah 2), bukan di parser.

## `.camera` (728 B)

```
id:
  name: str
  serial-number: str           # SENSITIF
  scanner-serial-number: str   # SENSITIF
  calibration-date: str
  is-internal: bool
cameras:                       # list, 1 entri pada data uji
  - unique-id: str             # SENSITIF
    image-size: {width: int, height: int}
    intrinsic-parameters:
      camera-model-type: str   # "RadialTangential"
      f, px, py, s, a: float
      k1, k2, k3, t1, t2: float
    mounting-parameters:
      boresights: [f, f, f]
      lever-arms: [f, f, f]
    time-offset: float
```

- Ukuran citra 3280 × 2464. [T prototipe]
- Mounting: boresight [roll, pitch, heading] dalam derajat, kira-kira rotasi 90° ditambah sudut kecil; lever arm dalam meter. [T struktur, H arti]
- `time-offset` sekitar 2,7·10⁵ pada data uji. Satuannya belum diketahui (bila µs, 0,27 s). [?]
- Arti persis intrinsik (satuan f, px, py dan peran s, a) belum terkonfirmasi. Parser menyimpannya apa adanya. [?]

## Berkas penimpaan pengguna (keputusan pemilik, 2026-12-20)

YAML dengan kunci yang sama seperti berkas vendor, di bawah dua kunci puncak:

```yaml
lidar:                       # subpohon seperti .profile
  calibration:
    selected: mounting-parameters
    mounting-parameters-per-beam:
      5:
        boresights: [0.0, 0.1, 0.0]
camera:                      # subpohon seperti .camera
  cameras:
    0:                       # indeks kamera
      time-offset: 0.0
```

- Hanya kunci yang ditulis yang diganti. Satuan sama dengan berkas vendor (derajat, meter).
- Kunci tidak dikenal, kunci metadata (serial, nama, tanggal), dan indeks di luar jangkauan ditolak dengan galat yang menyebut jalur kuncinya. Salah ketik tidak boleh diam-diam diabaikan.
