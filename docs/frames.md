# Frame dan konvensi sudut

Dokumen ini adalah sumber kebenaran konvensi frame untuk georeferensi (AGENTS.md §6). Tipe di crate `geo` (`Sensor`, `Body`, `Ned`, `Ecef`, `Vec3<F>`, `Rot<From, To>`) menegakkannya: salah frame menjadi galat kompilasi. Setiap contoh numerik di bawah punya tes dengan angka yang sama di `geo/src/`.

## Label status

- **[manual]**: tertulis di manual vendor.
- **[T via QC prototipe]**: tidak ada dokumen; prototipe lama menemukan konvensi ini dari QC data (pemeriksaan kualitas), bukan dari dokumentasi. Dikonfirmasi data di langkah 2.4.
- **[asumsi]**: belum ada sumber. Wajib dicek di langkah 2.4. Jangan dianggap fakta.
- **[konsisten data 2.4a]**: georeferensi pada kedua penerbangan hanya cocok antar-jalur bila konvensi ini dipakai bersama ([georef-axis.md](research/georef-axis.md)). Bukti gabungan, bukan bukti terpisah per konvensi.

## Frame

| Frame | Tipe | Sumbu | Status |
|---|---|---|---|
| Sensor (Hesai XT32M2X) | `Sensor` | Z = sumbu putar (atas), Y = azimut 0°, X ke kanan (tangan kanan) | Z, Y, tanda azimut, tanda elevasi: [manual]. Arah X: [konsisten data 2.4a] (gambar manual belum terbaca) |
| Badan (body) | `Body` | FRD: x maju, y kanan, z bawah | [T via QC prototipe], [konsisten data 2.4a] |
| Navigasi | `Ned` | NED: x utara, y timur, z bawah | [T via QC prototipe], [konsisten data 2.4a] |
| ECEF | `Ecef` | WGS84, sumbu standar | standar |

## Sudut sikap

`R_nb` memutar koordinat badan ke NED (`Rot<Body, Ned>`):

```
R_nb = Rz(yaw) · Ry(pitch) · Rx(roll)
```

`Rz`, `Ry`, `Rx` adalah matriks rotasi aktif standar (mis. `Rz(a) = [[cos a, -sin a, 0], [sin a, cos a, 0], [0, 0, 1]]`). Satuan radian di dalam kode; derajat hanya di batas I/O. Status: [T via QC prototipe].

- yaw positif searah jarum jam dilihat dari atas, dari utara ke timur;
- pitch positif = hidung naik;
- roll positif = sayap kanan turun.

Contoh numerik (tes `yaw_90_points_body_x_east`, `pitch_up_10_deg_gives_negative_down_component`, `roll_90_points_body_y_down`):

| Sikap | Vektor badan | Hasil di NED |
|---|---|---|
| yaw 90°, pitch 0, roll 0 | (1, 0, 0) depan | (0, 1, 0) timur |
| pitch +10°, roll 0, yaw 0 | (1, 0, 0) depan | (cos 10°, 0, −sin 10°) = (0,98481, 0, −0,17365): komponen down negatif, hidung naik |
| roll +90°, pitch 0, yaw 0 | (0, 1, 0) kanan | (0, 0, 1) bawah |

## Posisi

Tinggi ellipsoid `h` = altitude EKF_NAV (MSL, dari SBG) + undulation geoid. Ellipsoid WGS84: `a = 6378137,0 m`, `f = 1/298,257223563`, sehingga `b = a(1 − f) = 6356752,314245 m`. Status: [asumsi dari dokumentasi SBG]; dicek di 2.4.

Konversi geodetik (lintang φ, bujur λ, tinggi h) ke ECEF memakai rumus baku dengan `N = a / √(1 − e² sin² φ)` dan `e² = f(2 − f)`:

```
X = (N + h) cos φ cos λ
Y = (N + h) cos φ sin λ
Z = (N(1 − e²) + h) sin φ
```

Balikannya (`ecef_to_geodetic`) adalah iterasi titik-tetap pada lintang dengan 8 langkah. Pada penyapuan 1,2 juta titik (pengukuran sekali, bukan tes otomatis; tes proptest memakai batas `ROUNDTRIP_M` = 1e-6 m) (lintang −90°..90° langkah 0,1°, bujur langkah 5°, h = −500, 0, 20000 m) galat roundtrip maksimum 2,1e-9 m (ECEF) dan 2,8e-9 m (tinggi). Sumbu kutub (X = Y = 0) tidak menghasilkan NaN.

Contoh numerik (tes di `geo/src/wgs84.rs`):

| Geodetik (lintang, bujur, h) | ECEF |
|---|---|
| (0°, 0°, 0 m) | (6378137,0, 0, 0) = (a, 0, 0) |
| (90°, 0°, 0 m) kutub utara | (0, 0, 6356752,314245) = (0, 0, b) |
| (−6,2°, 106,8°, 50 m) | dihitung di tes dari rumus baku dengan bentuk N lain (b/a), selisih < 1e-6 m |

### R_ne (NED ke ECEF)

`Rot<Ned, Ecef>::at(lat, lon)`. Kolomnya adalah vektor satuan N, E, D dalam ECEF:

```
N = (−sin φ cos λ, −sin φ sin λ, cos φ)
E = (−sin λ, cos λ, 0)
D = (−cos φ cos λ, −cos φ sin λ, −sin φ)
```

Di (0°, 0°): N = +Z, E = +Y, D = −X (tes `r_ne_columns_at_a_known_point`). Tes properti: kolom ortonormal, det +1, dan `R_ne · (0, 0, 1)_NED` sama dengan arah D.

## Trajektori (sumber pose)

Pose untuk georeferensi berasal dari EKF real-time di `.sbg` (`geo::trajectory`), bukan dari PPK. Satu sampel = pasangan EKF_NAV dan EKF_EULER dengan waktu perangkat identik (pada kedua penerbangan 100% berpasangan, 50 Hz).

- **Waktu:** waktu perangkat di-unwrap dengan satu `DeviceClock`, lalu dipetakan ke GPST oleh `ClockModel::fit` (sama seperti `rustation info`).
- **Filter mode:** hanya sampel dengan `solution_status & 0xF == 4` pada KEDUA pesan. Arti nilai 4 (navigasi penuh) [asumsi dari dokumentasi SBG; halaman manual belum dikutip]. Pada sample1 85213 dari 85535 pasangan diterima, pada sample6 99403 dari 99779; sisanya mode 1 sampai 2 saat start-up.
- **Posisi:** lintang, bujur, dan tinggi ellipsoid (lihat bagian Posisi) diubah ke ECEF.
- **Interpolasi:** posisi linear di ECEF, sikap dengan slerp (jalur terpendek, sehingga yaw 179° ke −179° melewati 180°). `R_ne` dihitung dari posisi hasil interpolasi. Tepat di waktu sampel, hasilnya sampel itu.
- **Celah:** bila dua sampel pengapit berjarak lebih dari `MAX_GAP_NS` = 50 ms (toleransi disetujui pemilik, 2026-12-21; langkah EKF 20 ms), atau waktu di luar rentang, `pose` mengembalikan `None`.

Pengukuran sekali (tes data `geo/tests/trajectory_data.rs`, bukan jaminan):

| | sample1 | sample6 |
|---|---|---|
| Selisih kecepatan: (Δposisi ECEF / Δt, diputar ke NED di titik tengah) dikurangi rata-rata kecepatan NED EKF; median | 0,0022 m/s | 0,0021 m/s |
| persentil ke-90 | 0,038 m/s | 0,024 m/s |
| persentil ke-99 | 2,5 m/s | 2,2 m/s |
| RMS, maksimum | 0,74 m/s, 25,8 m/s | 0,43 m/s, 13,4 m/s |
| Median \|yaw − arah gerak − 180°\| pada kecepatan horizontal > 5 m/s | 2,6° | 5,8° |

Median kecil membuktikan ECEF, `R_ne`, tinggi ellipsoid, dan waktu konsisten. Ekor panjang (sekitar 1% pasangan di atas 2 m/s) berasal dari lompatan posisi EKF saat koreksi GNSS, bukan dari konversi. Pada kedua penerbangan yaw EKF sama dengan arah gerak ditambah 180°: sumbu x badan (IMU) menghadap ke belakang pesawat. Itu pemasangan IMU, bukan salah tanda yaw (salah tanda akan memisah garis terbang menjadi dua kelompok). `R_nominal` di 2.4 harus memperhitungkannya.

## Mekanisasi INS (ECEF)

Filter maju di `ins/` bekerja di ECEF. Keadaan nominal: posisi IMU `r_e`, kecepatan relatif Bumi `v_e` (diuraikan di ECEF), dan `C_eb` (`Rot<Body, Ecef>`, matriks badan ke ECEF; sama dengan `R_ne · R_nb`).

```
C_eb(+) = exp(−[ω_ie dt]×) · C_eb(−) · exp([(ω_ib − b_g) dt]×)       ω_ie = (0, 0, 7,292115e-5) rad/s
v_e(+)  = v_e(−) + (C_mid (f − b_a) + g(r_e) − 2 ω_ie × v_e) dt
```

`g` = gravitasi WGS84 dengan suku J2 ditambah sentrifugal (Groves 2013 §2.4.3); tes: 9,7803 m/s² di ekuator dan 9,8322 m/s² di kutub, selisih < 2e-3. IMU statik di titik ECEF tetap tidak bergeser (< 1e-6 m dalam 60 s).

**Galat sikap `ψ`:** `C_benar = (I + [ψ]×) C_taksir`, `ψ` diuraikan di ECEF, rad. Galat state adalah benar dikurangi taksiran (posisi, kecepatan, bias juga). Linearisasi:

```
d(δr)/dt = δv
d(δv)/dt = G δr − 2[ω_ie]× δv − [C f]× ψ − C δb_a
d(ψ)/dt  = −[ω_ie]× ψ − C δb_g
h(x) = r_imu + C_eb l_b      →   H = [I, 0, −[C l_b]×, 0, 0]
```

Tanda `F` diuji terhadap propagasi nonlinear (`transition_matrix_matches_the_nonlinear_propagation`).

- **Lever arm `l_b`** dari `.ys`: IMU ke antena, frame badan FRD. [asumsi] sampai langkah 4d.
- **Frame IMU = frame badan EKF SBG:** [konsisten data 4a]. Sudut antara rata-rata gaya spesifik pada jendela 5 s yang tenang (gyro rata-rata < 1 °/s, norma gaya ≈ g) dan `R_bn · (0, 0, −1)` dari sikap EKF: median 0,96° (sample1, 189 jendela) dan 1,26° (sample6, 124 jendela), maksimum 4,6° dan 4,3°; batas tes 2° pada median. Salah pemetaan sumbu memberi puluhan derajat. Sisa ~1° berasal dari percepatan nyata (angin, manuver) pada jendela yang dipilih, bukan dari kesalahan sumbu; belum dipisahkan.

## Smoother RTS (ins, langkah 4b)

Smoother berjalan di atas epoch pembaruan filter maju, dalam bentuk error-state (Groves 2013 §14.3; Rauch-Tung-Striebel 1965). Filter bersifat closed loop: di epoch `k` keadaan nominal sesudah pembaruan adalah `x_k+ = prior_k + dx_k`, galat `e_k` (benar dikurangi `x_k+`) memiliki rerata 0 dan kovarians `P_k+`. Galat relatif terhadap nominal *prior* epoch `k+1` adalah `e'_{k+1} = Φ e_k + w` (`Φ` = `updates[k+1].phi`, kovarians prior `P_{k+1}-`); taksiran maju untuk `e'_{k+1}` adalah `dx_{k+1}` dan rerata prediksinya 0. Dengan `s_k` = galat terhaluskan relatif terhadap nominal sesudah pembaruan `k`:

```
A_k   = P_k+ Φᵀ (P_{k+1}-)⁻¹                 (solusi Cholesky)
s_N   = 0
s_k   = A_k (s_{k+1} + dx_{k+1})             galat terhaluskan relatif prior k+1 = s_{k+1} + dx_{k+1}
P_k^s = P_k+ + A_k (P_{k+1}^s − P_{k+1}-) A_kᵀ
```

Koreksi `s` diterapkan seperti pembaruan filter (`r += δr`, `C = exp([ψ]×) C`, dst.). Filter maju juga menulis catatan *node* periodik tiap `RTS_NODE_S` = 0,2 s bila tidak ada pembaruan (`dx = 0`, `P- = P+`, Φ terakumulasi), sehingga RTS melewati celah GNSS dengan titik rapat. Pada laju IMU, koreksi untuk sampel di `[t_k, t_{k+1})` (catatan berurutan, paling jauh 0,2 s) diinterpolasi linear antara `s_k` (relatif nominal sesudah `k`) dan `s_{k+1} + dx_{k+1}` (relatif prior `k+1`, ujung rantai nominal yang sama). Sampel sebelum epoch pertama memakai `s_0 + dx_0`; sampel dari epoch terakhir tidak berubah. [shortcut: interpolasi linear antar node, bukan propagasi terhaluskan; tingkatkan bila 4d menunjukkan galat di antara node.] Memori: sekitar 5,8 KB per catatan (sample1 8516 catatan = 47 MiB, sample6 9932 = 55 MiB).

**Sigma di NED:** posisi dan kecepatan diputar dengan `R_neᵀ`. Galat sikap `ψ` (ECEF) menjadi rotasi galat badan `ε_b = C_ebᵀ ψ` (dari `C_benar = (I+[ψ]×)C = C(I+[ε_b]×)`), lalu sudut Euler ZYX: `[dφ, dθ, dψ] = T ε_b`, `T = [[1, sinφ tanθ, cosφ tanθ], [0, cosφ, −sinφ], [0, sinφ/cosθ, cosφ/cosθ]]`. Diuji: rotasi murni di sekitar bawah-lokal menjadi galat heading murni.

**Hasil (2026-12-22, `ins/tests/forward_data.rs`)** dicatat di log sesi; separasi maju-vs-terhaluskan tidak setara dengan separasi maju-mundur vendor (0,0216 m horizontal, 0,019 m vertikal, roll/pitch 0,0183°, heading 0,2227°).

## Frame sensor Hesai

Azimut positif searah jarum jam dilihat dari atas (dari +Y menuju +X), elevasi positif ke atas. `sensor::hesai_point(r, az, el)`:

```
x = r · cos(el) · sin(az)
y = r · cos(el) · cos(az)
z = r · sin(el)
```

Z, Y, dan tanda sudut: [manual]. Arah X ke kanan: [konsisten data 2.4a]. Contoh (tes di `geo/src/sensor.rs`, r = 10 m):

| Azimut | Elevasi | Hasil |
|---|---|---|
| 0° | 0° | (0, 10, 0): +Y |
| 90° | 0° | (10, 0, 0): +X |
| apa saja | +90° | (0, 0, 10): +Z |

## Mounting

`R_bs` (`Rot<Sensor, Body>`) memutar koordinat sensor ke badan:

```
R_bs = R_boresight · R_nominal
R_boresight = Rz(heading) · Ry(pitch) · Rx(roll)      (dari boresight .profile, [roll, pitch, heading])
```

- `R_nominal` adalah salah satu dari 24 pemetaan sumbu (matriks permutasi bertanda dengan det +1; `AxisMap::ALL`, urutan tetap, indeks 0 = identitas). Pilihan `R_nominal` ditetapkan dengan data di langkah 2.4; sampai saat itu tidak ada nilai bawaan.
- `R_nominal` untuk Qube 640 = `AxisMap::ALL[19]` (`QUBE640_AXIS_MAP`): x badan = z sensor, y badan = −x sensor, z badan = −y sensor. [konsisten data 2.4a]
- Urutan `R_boresight` di atas dan penerapannya setelah `R_nominal`: [asumsi]; sudutnya < 1°, di bawah daya pisah metrik 2.4a, dicek terhadap pembanding di 2.6.
- Lever arm `l_b`: dalam frame badan FRD, meter. [asumsi]

## Rumus georeferensi

Diimplementasikan di `geo/src/georef.rs` (langkah 2.4a):

```
p_e = r_e + R_ne · R_nb · (R_bs · p_s + l_b)
```

`p_s` titik di frame sensor, `l_b` lever arm di badan, `R_nb` dari EKF_EULER, `r_e` posisi antena/IMU dalam ECEF (dari geodetik EKF_NAV dengan tinggi ellipsoid), `R_ne` di lintang-bujur yang sama. Setiap faktor sudah bertipe sehingga urutan salah tidak dapat dikompilasi.

## Scan angle

Field scan angle LAS diisi dengan sudut lintang-lintasan (cross-track) arah sinar di frame body. Status: keputusan pemilik 2026-12-22. Sensor berputar 360°, jadi tidak ada sudut scan alami; definisi ini dipilih supaya bisa dipakai menyaring sudut pandang (`rustation process --scan-angle <deg>`, nanti juga di GUI).

```
d_b = R_bs · p_s(r = 1)          (arah saja: tanpa lever arm, tanpa pose)
scan_angle = atan2(d_b.y, d_b.z)  (radian, rentang [−π, π])
```

- 0 = lurus ke bawah body (sumbu z FRD).
- Positif = ke kanan body (+y), negatif = ke kiri.
- Tidak bergantung pada roll pesawat: sudut diukur terhadap body, bukan terhadap vertikal lokal.

Contoh numerik (tes di `geo/src/georef.rs`):

| Arah sinar di body | Scan angle |
|---|---|
| (0, 0, 1) bawah | 0 |
| (0, 1, 0) kanan | +90° |
| (0, −1, 0) kiri | −90° |

## Kamera

Tipe `rustation_camera::Camera`: x ke kanan citra, y ke bawah citra, z ke depan (sumbu optik). Piksel `(u, v)`: u ke kanan, v ke bawah, asal di pojok kiri atas; piksel ke-i menutupi `[i, i+1)`. Status semua butir di bagian ini: diukur dengan konsistensi data pada kedua penerbangan ([kamera.md](research/kamera.md)), bukan dari dokumentasi vendor.

```
R_bc = R_kecil · R_nominal                 (kamera ke body)
R_kecil = Rz(−heading') · Ry(−pitch') · Rx(−roll')
sudut' = sudut boresight .camera dikurangi kelipatan 90° terdekat
p_c = R_bcᵀ (R_nbᵀ R_neᵀ (p_e − r_e) − l_b)
```

- `R_nominal` = `AxisMap::ALL[8]` (`QUBE640_CAMERA_AXIS_MAP`): x body = −y kamera, y body = x kamera, z body = z kamera. Jadi kanan citra = +y body, bawah citra = −x body = arah terbang (x body menghadap belakang pesawat).
- Sudut kecil dipakai dengan tanda dibalik (`QUBE640_BORESIGHT`).
- `l_b`: lever arm `.camera`, frame badan FRD, meter. [asumsi], tidak teruji terpisah.
- Waktu foto = EVENT_C + 0,25 s (`DEFAULT_PHOTO_LATENCY_S`); foto ke-i memakai event ke-(i+1).

Proyeksi (pinhole + Brown), `x = X/Z`, `y = Y/Z`, `r² = x² + y²`, `g = 1 + k1 r² + k2 r⁴ + k3 r⁶`:

```
x_d = x g + t1 (r² + 2x²) + 2 t2 x y
y_d = y g + 2 t1 x y + t2 (r² + 2y²)
u = cx + fx x_d + s y_d,   v = cy + fy y_d
```

Titik di belakang kamera, di luar radius tempat polinomial radial berbalik, atau di luar citra tidak diproyeksikan.

Contoh numerik sintetis (tes `nadir_example_of_frames_md` di `camera/src/model.rs`): kamera 1000 × 800, `f` = 500 px, `(cx, cy)` = (500, 400), tanpa distorsi, lever arm nol, boresight diabaikan, `R_nominal` di atas. Pesawat datar, terbang ke utara (yaw 180°), titik 10 m di utara dan 100 m di bawah:

| Frame | Koordinat |
|---|---|
| kamera | (0, 10, 100) m |
| piksel | u = 500, v = 450 (di bawah pusat, ke arah terbang) |

## CRS peta

Keluaran LAS memakai WGS 84 / UTM, yaitu EPSG:326zz (utara) atau 327zz (selatan) ([ADR-011](adr/ADR-011-crs.md)). Rumus dan hasil uji ada di [crs-utm.md](research/crs-utm.md).

- **Zona:** satu zona untuk seluruh penerbangan, dari bujur pose tengah: `zona = floor((λ° + 180) / 6) + 1`, dengan λ dibungkus ke [−180°, 180°) (jadi 180° = zona 1). Belahan selatan bila φ < 0; −0,0 dihitung utara. Zona pilihan pemanggil juga diterima.
- **Proyeksi:** Transverse Mercator, k0 = 0,9996, meridian tengah `6·zona − 183°`, easting = 500 000 m + x, northing = y (utara) atau 10 000 000 m + y (selatan).
- **Tinggi:** tinggi ellipsoid WGS84, tidak diubah. Belum ada geoid.

Contoh numerik (tes di `geo/src/utm.rs`):

| Geodetik | Zona | Easting, northing |
|---|---|---|
| φ = 0°, λ = 105° | 48N | 500 000, 0 |
| φ = 0°, λ = 105° | 48S | 500 000, 10 000 000 |
| φ = 90° (meridian tengah) | sembarang, utara | 500 000, 9 997 964,943 (k0 × seperempat meridian) |
