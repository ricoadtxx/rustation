//! Every user-visible string, in both languages (ADR-013).

use crate::flights::Stamp;
use crate::job::Phase;
use crate::options::{self, Field, Problem, Values};
use crate::project::Issue;
use crate::station::{LOW_COVERAGE, SbetRefusal};
use crate::strip_report::{Change, Item, Verdict};
use crate::track::{Track, TrackSegment, seconds};
use crate::viewer::SegmentKind;
use crate::yaml::{FileError, Reason};
use rustation_geo::GcpError;
use rustation_time::GpsTime;
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Lang {
    #[default]
    Id,
    En,
}

impl Lang {
    pub fn code(self) -> &'static str {
        match self {
            Self::Id => "id",
            Self::En => "en",
        }
    }

    pub fn from_code(code: &str) -> Option<Self> {
        match code {
            "id" => Some(Self::Id),
            "en" => Some(Self::En),
            _ => None,
        }
    }

    fn pick<'a>(self, id: &'a str, en: &'a str) -> &'a str {
        match self {
            Self::Id => id,
            Self::En => en,
        }
    }
}

macro_rules! texts {
    ($($name:ident => ($id:literal, $en:literal),)*) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        pub enum Text {
            $($name,)*
        }

        impl Text {
            pub const ALL: &[Self] = &[$(Self::$name),*];

            pub fn get(self, lang: Lang) -> &'static str {
                let (id, en) = match self {
                    $(Self::$name => ($id, $en),)*
                };
                match lang {
                    Lang::Id => id,
                    Lang::En => en,
                }
            }
        }
    };
}

texts! {
    AppName => ("RUSTATION", "RUSTATION"),
    Language => ("Bahasa", "Language"),
    Indonesian => ("Bahasa Indonesia", "Bahasa Indonesia"),
    English => ("English", "English"),
    Settings => ("Pengaturan", "Settings"),
    RemoveOutliersHint => (
        "Hanya titik yang terpencil yang dibuang. Data mentah tetap utuh. Berlaku saat diproses.",
        "Only isolated points are removed. The raw data stays. Takes effect at processing."
    ),
    OpenProjectFirst => ("Buka proyek dulu.", "Open a project first."),
    RtklibFolder => ("Folder alat RTKLIB (opsional)", "RTKLIB tools folder (optional)"),
    NewProject => ("Proyek baru", "New project"),
    ProjectName => ("Nama proyek", "Project name"),
    ProjectLocation => ("Lokasi", "Location"),
    Browse => ("Pilih...", "Browse..."),
    ClearField => ("Kosongkan", "Clear"),
    FilterRinex => ("Observasi RINEX", "RINEX observation"),
    FilterGcp => ("Berkas GCP", "GCP file"),
    FilterTiff => ("GeoTIFF", "GeoTIFF"),
    FilterYaml => ("YAML", "YAML"),
    FilterAll => ("Semua berkas", "All files"),
    FilterProject => ("Proyek RUSTATION", "RUSTATION project"),
    ProjectMoved => ("Proyek disimpan ke berkas lain", "The project was saved to another file"),
    ProjectMovedHint => (
        "Berkas semula rusak atau bukan proyek ini lagi, dan dibiarkan. Proyek sekarang ada di:",
        "The earlier file is damaged or no longer this project, and was left as it is. The project is now in:"
    ),
    CloseProjectFirst => ("Proyek lain tidak dibuka", "The other project was not opened"),
    CloseProjectFirstHint => (
        "Kembali ke beranda dulu, lalu buka berkas proyek itu.",
        "Go back to the home screen first, then open that project file."
    ),
    FilterProfile => ("Kalibrasi LiDAR", "LiDAR calibration"),
    FilterCamera => ("Kalibrasi kamera", "Camera calibration"),
    ProjectNameHint => ("mis. Survei Sungai 2026", "e.g. River survey 2026"),
    Discard => ("Batal", "Cancel"),
    ChooseFile => ("Pilih berkas...", "Choose file..."),
    DefaultFile => ("Bawaan", "Default"),
    DetailName => ("Nama", "Name"),
    Scanner => ("Scanner", "Scanner"),
    CalibrationDate => ("Tanggal kalibrasi", "Calibration date"),
    SerialNumber => ("Nomor seri", "Serial number"),
    ScannerSerial => ("Nomor seri scanner", "Scanner serial number"),
    CameraModel => ("Model", "Model"),
    ImageWidth => ("Lebar gambar (piksel)", "Image width (pixels)"),
    ImageHeight => ("Tinggi gambar (piksel)", "Image height (pixels)"),
    Intrinsics => ("Intrinsik", "Intrinsics"),
    UsedPerBeam => ("Dipakai: parameter per beam", "Used: per-beam parameters"),
    UsedGlobal => ("Dipakai: parameter global", "Used: global parameters"),
    NothingChosen => (
        "Belum ada berkas yang dipakai. Klik satu berkas di daftar.",
        "No file is in use. Click one in the list."
    ),
    AutomaticPerFlight => (
        "Otomatis: tiap penerbangan memakai berkasnya sendiri.",
        "Automatic: every flight uses its own file."
    ),
    AllFlights => (
        "Berkas ini berlaku untuk semua penerbangan proyek.",
        "This file applies to all flights of the project."
    ),
    ForNewProjects => (
        "Berkas yang dipilih di sini dipakai setiap proyek baru. Proyek yang sudah ada tidak berubah.",
        "A file chosen here is used by every new project. Existing projects do not change."
    ),
    ClearChoice => ("Hapus pilihan", "Clear the choice"),
    NoteCameraOnlyColour => (
        "Berkas kamera hanya dipakai saat pewarnaan dari foto udara.",
        "The camera file is used only when colouring from aerial photos."
    ),
    UseProjectSettings => ("Pakai pengaturan proyek", "Use the project's settings"),
    ChangeByHand => (
        "Ubah nilai secara manual (lanjutan)",
        "Change values by hand (advanced)"
    ),
    NoteByHand => (
        "Hanya bila nilai di berkas perlu diganti, dengan mengetik angka atau lewat berkas YAML; berlaku untuk LiDAR dan kamera sekaligus.",
        "Only when values of the file have to be replaced, by typing numbers or with a YAML file; one choice for LiDAR and camera."
    ),
    NoteRtklib => (
        "Folder program RTKLIB untuk menghitung trajektori sendiri (PPK). Boleh dikosongkan.",
        "Folder of the RTKLIB programs for computing your own trajectory (PPK). May be left empty."
    ),
    Projects => ("Proyek", "Projects"),
    NoProjects => ("Belum ada proyek", "No projects yet"),
    NoProjectsHint => (
        "Buat proyek baru, atau buka berkas proyek (.rstn) yang sudah ada.",
        "Create a new project, or open the file (.rstn) of an existing one."
    ),
    Create => ("Buat proyek", "Create project"),
    OpenProject => ("Buka proyek", "Open project"),
    Open => ("Buka", "Open"),
    Home => ("Beranda", "Home"),
    Colour => ("Pewarnaan", "Colouring"),
    PageColour => ("Sumber warna", "Colour source"),
    PaintNone => ("Tanpa warna", "No colour"),
    ChooseColour => ("Pilih sumber warna dulu.", "Choose a colour source first."),
    PaintPhotos => ("Foto udara dari penerbangan", "Aerial photos of the flight"),
    PaintOrtho => ("Ortomosaik (GeoTIFF)", "Orthomosaic (GeoTIFF)"),
    NotePhotos => (
        "Tiap penerbangan butuh foto udaranya dan satu berkas kalibrasi kamera (.camera). Bila dikosongkan, dipakai folder EmbeddedCameraPhotos dan berkas di calibration/Camera di folder penerbangan. Foto milik satu penerbangan: bila penerbangannya lebih dari satu, isi folder yang berbeda di pengaturan pewarnaan sendiri tiap penerbangan. Fotonya harus set .jpg asli yang lengkap dari penerbangan itu, tanpa ada yang dihapus.",
        "Each flight needs its aerial photos and one camera calibration file (.camera). Left empty, the folder EmbeddedCameraPhotos and the file in calibration/Camera of the flight folder are used. Photos belong to one flight: with several flights, set a different folder in each flight's own colouring settings. The photos must be the complete original .jpg set of the flight, none deleted."
    ),
    NoteLatency => (
        "Selang dari tanda waktu kamera sampai foto benar-benar diambil. Kosongkan untuk 0.25 detik.",
        "Delay from the camera time mark to the moment the photo is taken. Leave empty for 0.25 seconds."
    ),
    NoteOrtho => (
        "Berkas harus GeoTIFF RGB (8 atau 16 bit) di zona UTM WGS84 yang sama dengan keluaran, dan mencakup area semua penerbangan yang memakainya. Ortomosaik dimuat utuh ke memori, paling besar 4 GiB setelah didekode (sekitar 0,4 km2 pada piksel 2 cm dengan kanal alpha).",
        "The file must be an RGB GeoTIFF (8 or 16 bit) in the same UTM zone (WGS84) as the output, and must cover the area of every flight that uses it. The orthomosaic is held in memory whole, at most 4 GiB decoded (about 0.4 km2 at 2 cm pixels with an alpha band)."
    ),
    NoteColourCost => (
        "Pemrosesan berwarna jelas lebih lama; dengan foto udara butuh sekitar 2 GB memori. Halangan belum ditangani: atap dan tajuk pohon bisa mewarnai tanah di bawahnya.",
        "Coloured processing takes clearly longer; with aerial photos it needs about 2 GB of memory. There is no occlusion handling yet: roofs and tree crowns can colour the ground below them."
    ),
    SearchProjects => ("Cari proyek", "Search projects"),
    NoMatch => ("Tidak ada proyek yang cocok.", "No project matches."),
    PastFlights => ("Penerbangan lama", "Past flights"),
    AddDataFolder => ("Tambah folder data", "Add data folder"),
    RemoveFromList => ("Hapus dari daftar", "Remove from the list"),
    Rescan => ("Pindai ulang", "Rescan"),
    NoDataFolder => ("Belum ada folder data", "No data folder yet"),
    NoDataFolderHint => (
        "Tambahkan folder yang berisi penerbangan lama. Isinya hanya dibaca, tidak diubah.",
        "Add a folder that holds past flights. It is only read, never changed."
    ),
    Scanning => ("Memindai...", "Scanning..."),
    NoFlightFound => (
        "Tidak ditemukan penerbangan (folder dengan tepat satu .sbg, .hesai, dan .ys, paling dalam 3 tingkat).",
        "No flight found (a folder with exactly one .sbg, .hesai and .ys, at most 3 levels down)."
    ),
    NoFlightMatch => ("Tidak ada penerbangan yang cocok.", "No flight matches."),
    SearchFlights => ("Cari penerbangan", "Search flights"),
    ColumnFlight => ("Penerbangan", "Flight"),
    ColumnDate => ("Waktu (UTC)", "Time (UTC)"),
    ColumnSize => ("Ukuran", "Size"),
    ColumnSbet => ("SBET", "SBET"),
    ColumnLas => ("LAS", "LAS"),
    ColumnProjects => ("Proyek", "Projects"),
    Yes => ("ada", "yes"),
    AddToProject => ("Tambah ke proyek", "Add to project"),
    NoteViewOverride => (
        "Penimpaan kalibrasi sedang aktif: pemrosesan memakai nilai yang ditimpa, bukan hanya isi berkas ini.",
        "A calibration override is active: processing uses the overridden values, not this file alone."
    ),
    ReadingCalibration => ("Membaca kalibrasi...", "Reading the calibration..."),
    NoProfile => (
        "Belum ada berkas .profile. Pilih berkasnya.",
        "There is no .profile file yet. Choose one."
    ),
    NoCamera => (
        "Belum ada berkas .camera. Pilih berkasnya.",
        "There is no .camera file yet. Choose one."
    ),
    ManyCameras => (
        "Berkas ini memuat bukan tepat satu kamera: pemrosesan akan menolaknya.",
        "This file does not hold exactly one camera: processing refuses it."
    ),
    ReadStopped => (
        "Pembacaan berhenti sebelum selesai. Buka lagi Pengaturan.",
        "Reading stopped before it finished. Open the settings again."
    ),
    Beam => ("Beam", "Beam"),
    Boresight => ("Boresight roll, pitch, heading (derajat)", "Boresight roll, pitch, heading (degrees)"),
    LeverArm => ("Lever arm x, y, z (m)", "Lever arm x, y, z (m)"),
    RollDeg => ("Roll (°)", "Roll (°)"),
    PitchDeg => ("Pitch (°)", "Pitch (°)"),
    HeadingDeg => ("Heading (°)", "Heading (°)"),
    XMetres => ("X (m)", "X (m)"),
    YMetres => ("Y (m)", "Y (m)"),
    ZMetres => ("Z (m)", "Z (m)"),
    TimeOffset => (
        "Time offset (seperti di berkas, tidak dipakai pemrosesan)",
        "Time offset (as in the file, not used by processing)"
    ),
    ReadingProject => ("Membaca proyek...", "Reading the project..."),
    ProjectUnreadable => ("Proyek tidak bisa dibaca.", "The project cannot be read."),
    Close => ("Tutup", "Close"),
    LeaveUnsaved => ("Tutup tanpa menyimpan", "Close without saving"),
    SettingsFor => ("Pengaturan untuk", "Settings for"),
    WholeProject => ("Seluruh proyek", "Whole project"),
    UsesProject => (
        "Penerbangan ini memakai pengaturan proyek.",
        "This flight uses the project's settings."
    ),
    ResultGone => (
        "Folder atau berkas hasil tidak ada lagi: sudah dipindah, diganti nama, atau dihapus.",
        "The result folder or file is gone: it was moved, renamed or deleted."
    ),
    OutputFolder => ("Folder keluaran (jalur lengkap)", "Output folder (full path)"),
    Import => ("Tambah penerbangan", "Add flights"),
    FlightFolders => (
        "Folder penerbangan, satu jalur lengkap per baris",
        "Flight folders, one full path per line"
    ),
    DropHint => (
        "Folder juga bisa diseret ke jendela ini.",
        "Folders can also be dragged onto this window."
    ),
    Add => ("Tambah", "Add"),
    Flights => ("Penerbangan", "Flights"),
    NoFlights => ("Belum ada penerbangan", "No flights yet"),
    NoFlightsHint => (
        "Pakai ikon Tambah penerbangan di kiri, atau seret folder ke jendela ini.",
        "Use the Add flights icon on the left, or drag a folder onto this window."
    ),
    Process => ("Proses", "Process"),
    ProcessTip => (
        "Memproses semua penerbangan proyek yang belum selesai.",
        "Processes all flights of the project that are not done yet."
    ),
    OpenProjectFolder => ("Buka folder proyek", "Open project folder"),
    StateNotStarted => ("belum dimulai", "not started"),
    StateRunning => ("sedang diproses", "running"),
    StateDone => ("selesai", "done"),
    StateFailed => ("gagal", "failed"),
    StateCancelled => ("dibatalkan", "cancelled"),
    StateInterrupted => ("terputus, jalankan lagi", "interrupted, run again"),
    Processing => ("Memproses", "Processing"),
    Working => ("Sedang bekerja", "Working"),
    Cancel => ("Batalkan", "Cancel"),
    Cancelling => ("Membatalkan...", "Cancelling..."),
    ConfirmClose => (
        "Pemrosesan masih berjalan. Hentikan dan tutup aplikasi?",
        "Processing is still running. Stop it and close the application?"
    ),
    StopAndClose => ("Hentikan dan tutup", "Stop and close"),
    KeepRunning => ("Lanjutkan pemrosesan", "Keep processing"),
    Dismiss => ("Tutup pesan", "Dismiss"),
    SettingsError => ("Pengaturan tidak bisa dibaca atau disimpan", "Cannot read or save settings"),
    ProjectError => ("Proyek tidak bisa dibuat, dibuka, atau disimpan", "Cannot create, open, or save the project"),
    ImportError => ("Folder tidak ditambahkan", "Folders not added"),
    PathError => ("Isi jalur lengkap", "Enter a full path"),
    NoPipeline => ("Program pemroses tidak ditemukan", "Processing program not found"),
    NothingToDo => (
        "Tidak ada penerbangan yang bisa diproses.",
        "There is no flight to process."
    ),
    Failure => ("Pemrosesan gagal. Rincian:", "Processing failed. Details:"),
    GenerateSbet => ("Generate SBET (PPK + INS)", "Generate SBET (PPK + INS)"),
    LoadSbet => ("Muat SBET...", "Load SBET..."),
    SbetTitle => ("GENERATE SBET", "GENERATE SBET"),
    StepBase => ("Base", "Base"),
    StepExport => ("Ekspor", "Export"),
    LabelBaseObs => ("Observasi base (RINEX)", "Base observations (RINEX)"),
    LabelLat => ("Lintang", "Latitude"),
    LabelLon => ("Bujur", "Longitude"),
    LabelHeight => ("Tinggi (meter)", "Height (metres)"),
    LabelHeightType => ("Jenis tinggi", "Height type"),
    LabelGeoid => ("Geoid N (meter)", "Geoid N (metres)"),
    LabelDatum => ("Datum", "Datum"),
    LabelAntenna => ("Tinggi antena (meter)", "Antenna height (metres)"),
    LabelAntennaRef => ("Acuan tinggi antena", "Antenna height measured to"),
    Arp => ("ARP (dari RINEX)", "ARP (from RINEX)"),
    LabelBaseName => ("Nama BM", "Benchmark name"),
    BaseNameExample => ("mis. BM_01", "e.g. BM_01"),
    LabelLever => ("Lever arm antena GNSS", "GNSS antenna lever arm"),
    LeverFromFlight => ("Dibaca dari berkas .ys penerbangan", "Read from the flight's .ys file"),
    NoteLever => (
        "Tidak perlu diisi. Penerbangan tanpa nilai ini di berkas .ys tidak bisa diolah.",
        "Nothing to type. A flight whose .ys file lacks it cannot be computed."
    ),
    LabelSnr => ("SNR mask", "SNR mask"),
    LabelReport => ("Laporan", "Report"),
    ReportAlways => (
        "Laporan PDF selalu ditulis di folder keluaran.",
        "A PDF report is always written into the output folder."
    ),
    LabelRtklib => ("Alat PPK (RTKLIB)", "PPK tools (RTKLIB)"),
    NoteSbetOutput => (
        "Berkas ditulis langsung ke folder ini. Yang sudah ada tidak ditimpa; namanya diberi _2, _3.",
        "The files go straight into this folder. Nothing there is overwritten; the names get _2, _3."
    ),
    OutputNeeded => ("Folder keluaran belum diisi.", "Enter the output folder."),
    AlsoOthers => (
        "Buat juga untuk penerbangan lain dengan base yang sama",
        "Also make it for the other flights with the same base"
    ),
    MakeSbet => ("Proses SBET", "Process SBET"),
    SbetRunning => ("Membuat SBET", "Making the SBET"),
    SbetDone => ("SBET selesai", "SBET made"),
    SbetFailed => ("SBET gagal", "SBET failed"),
    UsedAtProcess => ("Dipakai saat Proses.", "Used by Process."),
    SbetRefused => ("SBET tidak dipakai", "SBET not used"),
    UseSbg => ("Pakai trajektori .sbg", "Use the .sbg trajectory"),
    SelectFlightFirst => ("pilih penerbangan dulu", "select a flight first"),
    WhileRunning => ("sedang memproses", "a run is active"),
    Strips => ("Strip adjustment", "Strip adjustment"),
    StepPayload => ("Payload", "Payload"),
    PageGeneral => ("Umum", "General"),
    PageLidar => ("LiDAR", "LiDAR"),
    PageCamera => ("Kamera", "Camera"),
    TipCoordinate => (
        "Koordinat hasil pengukuran titik base. Derajat desimal (-7.5 atau 7.5 S) atau derajat menit detik (7 30 15.2 S). Huruf N/S/E/W atau U/S/T/B; desimal memakai titik.",
        "The surveyed point of the base. Decimal degrees (-7.5 or 7.5 S) or degrees minutes seconds (7 30 15.2 S). Letters N/S/E/W or U/S/T/B; use a decimal point."
    ),
    HeightEllipsoid => ("Tinggi elipsoid", "Ellipsoid height"),
    HeightOrthometric => ("Tinggi ortometrik", "Orthometric height"),
    TipHeight => (
        "Elipsoid adalah tinggi dari GNSS; ortometrik adalah tinggi dari muka laut rata-rata (geoid).",
        "Ellipsoid height is what GNSS gives; orthometric height is measured from mean sea level (the geoid)."
    ),
    GeoidSbg => ("Ambil geoid N dari berkas .sbg", "Take the geoid N from the .sbg file"),
    GeoidTyped => ("Ketik geoid N", "Type the geoid N"),
    TipGeoid => (
        "Geoid N adalah selisih tinggi elipsoid dikurangi tinggi ortometrik di lokasi itu.",
        "The geoid N is ellipsoid height minus orthometric height at that place."
    ),
    TipAntenna => (
        "Jarak tegak dari titik base di tanah ke antena; isi 0 bila koordinat base sudah di antena.",
        "Vertical distance from the ground mark to the antenna; type 0 if the base position is already at the antenna."
    ),
    SnrDefault => ("SNR mask bawaan", "Default SNR mask"),
    SnrTyped => ("Ketik SNR mask", "Type an SNR mask"),
    SnrOff => ("Tanpa SNR mask", "No SNR mask"),
    NoteSnr => (
        "SNR mask membuang sinyal satelit yang lemah, misalnya akibat pepohonan.",
        "The SNR mask drops weak satellite signals, for example under trees."
    ),
    OverrideNone => ("Tanpa penimpaan", "No overrides"),
    OverrideFile => ("Berkas penimpaan YAML", "Override YAML file"),
    OverrideTyped => ("Ketik nilai", "Typed values"),
    NoteLidar => (
        "Boresight adalah sudut pemasangan sensor; lever arm adalah jarak sensor dari acuan IMU. Nilai LiDAR yang diketik berlaku sebagai satu pemasangan untuk semua beam. Isi keenam angka atau kosongkan semua.",
        "Boresight is the mounting angle of the sensor; the lever arm is its offset from the IMU reference. Typed LiDAR values are one mounting for all beams. Fill all six numbers or none."
    ),
    NoteCamera => (
        "Dipakai hanya bila sumber warna adalah foto udara (lihat Pewarnaan). Kosongkan yang tidak diubah. Nilai time-offset di berkas kamera tidak dipakai: waktu foto diatur dengan latensi foto di Pewarnaan.",
        "Used only when the colour comes from the aerial photos (see Colouring). Leave empty what you do not change. The time-offset of the camera file is not used: set the photo time with the photo latency under Colouring."
    ),
    NoteAdjust => (
        "Menyamakan tinggi antar jalur terbang yang bertumpang dan mengoreksi boresight sensor; waktu proses sekitar dua kali lebih lama.",
        "Matches the heights of overlapping flight lines and also corrects the sensor boresight; processing takes about twice as long."
    ),
    NoteGcp => (
        "GCP adalah titik kontrol di tanah. Baris pertama berkas harus persis \"ID X Y Z\", lalu satu titik per baris: ID, easting, northing UTM, tinggi elipsoid. Tanpa strip adjustment, GCP hanya memeriksa point cloud. Dengan adjustment, GCP juga menggeser tingginya, sehingga RMSE bukan lagi uji akurasi yang independen.",
        "A GCP is a surveyed ground point. The first line of the file must be exactly \"ID X Y Z\", then one point per line: ID, UTM easting, northing, ellipsoid height. Without strip adjustment the GCPs only check the cloud. With it they also shift its height, so the RMSE is then no independent accuracy check."
    ),
    NoteScan => (
        "Hanya titik dengan sudut pindai sampai batas ini yang ditulis. Kosongkan untuk semua.",
        "Only points within this scan angle are written. Leave empty for all."
    ),
    CheckingFiles => ("Memeriksa berkas...", "Checking files..."),
    ReportCut => (
        "(Sebagian baris di tengah laporan dipotong.)",
        "(Some lines in the middle of the report were cut.)"
    ),
    Outdated => (
        "Pengaturan sudah berubah sejak hasil ini dibuat.",
        "The settings changed since this result was made."
    ),
    SettingsIncomplete => ("Lengkapi pengaturan dulu", "Complete the settings first"),
    StepTrajectory => ("Langkah: menghitung trajektori", "Step: computing the trajectory"),
    StepCloud => ("Langkah: membuat point cloud", "Step: making the point cloud"),
    Leftovers => (
        "Ada folder yang belum selesai dari proses sebelumnya di folder keluaran. RUSTATION tidak menghapusnya; periksa lalu hapus sendiri bila tidak dipakai.",
        "The output folder holds unfinished folders of earlier runs. RUSTATION does not delete them; check them and delete them yourself if not needed."
    ),
    View3d => ("Tampilan 3D", "3D view"),
    ViewTop => ("Tampak atas", "Top view"),
    ViewPerspective => ("Perspektif", "Perspective"),
    ViewFit => ("Paskan", "Fit"),
    ViewGrid => ("Grid tanah", "Ground grid"),
    ColorBy => ("Warna titik", "Point colour"),
    PointSizeName => ("Ukuran titik", "Point size"),
    PointAuto => ("Otomatis", "Automatic"),
    InfoTitle => ("INFO PENERBANGAN", "FLIGHT INFO"),
    InfoOpen => ("Bentangkan info", "Expand info"),
    InfoClose => ("Ciutkan info", "Collapse info"),
    ActiveTitle => ("JALUR TERPILIH", "SELECTED LINE"),
    TimelineHint => (
        "Klik jalur di 3D atau di daftar untuk mengatur rentangnya",
        "Click a line in 3D or in the list to set its range"
    ),
    SelectAll => ("Semua", "All"),
    SelectNone => ("Tidak ada", "None"),
    MakeTransit => ("Jadikan transit", "Make transit"),
    MakeSurvey => ("Jadikan jalur survei", "Make survey line"),
    BackToAuto => ("Kembali ke otomatis", "Back to automatic"),
    Edited => ("diubah", "modified"),
    Run => ("Jalankan", "Run"),
    Save => ("Simpan", "Save"),
    FlightLines => ("Jalur", "Flight lines"),
    StripForProject => (
        "Strip adjustment, GCP, dan batas sudut pindai berlaku untuk seluruh proyek.",
        "Strip adjustment, GCP and the scan angle limit apply to the whole project."
    ),
    RunsThisOnly => (
        "\"Jalankan\" memproses penerbangan ini saja.",
        "\"Run\" processes this flight only."
    ),
    SolvedTogether => ("Diselesaikan bersama:", "Solved together:"),
    RunsAllAgain => (
        "\"Jalankan\" memproses semuanya lagi. Penerbangan yang tidak bertampalan disesuaikan sendiri.",
        "\"Run\" processes all of them again. A flight that overlaps no other is adjusted on its own."
    ),
    OtherZone => (
        "Zona UTM berbeda, tidak tampil bersama penerbangan di zona lain.",
        "In another UTM zone: not shown together with flights of other zones."
    ),
    OpenJointReport => ("Buka laporan gabungan", "Open combined report"),
    PhaseCollect => (
        "Langkah: mengumpulkan data strip",
        "Step: collecting the strip data"
    ),
    PhaseAdjust => (
        "Langkah: menyelesaikan adjustment bersama",
        "Step: solving the joint adjustment"
    ),
    PhaseWrite => (
        "Langkah: menulis point cloud terkoreksi",
        "Step: writing the corrected point cloud"
    ),
    PhaseReport => (
        "Langkah: membuat laporan gabungan",
        "Step: making the combined report"
    ),
    PhaseClean => (
        "Langkah: menghapus berkas sementara",
        "Step: removing temporary files"
    ),
    StripSharedLines => (
        "Pilihan ini hanya berlaku saat memproses dengan strip adjustment. Tanpa strip adjustment, yang diproses adalah jalur yang rentangnya diubah, atau semua jalur bila tidak ada yang diubah.",
        "This choice applies to strip adjustment runs only. Without strip adjustment the lines whose range was changed are processed, or all lines when none was."
    ),
    StripRunsWithProcessing => (
        "Adjustment dijalankan bersama pemrosesan, karena angka sesudahnya butuh lintasan kedua atas data yang sama.",
        "The adjustment runs together with processing, because the figures after it need a second pass over the same data."
    ),
    CorrectionChosen => (
        "Strip adjustment dipilih untuk pemrosesan.",
        "Strip adjustment is chosen for processing."
    ),
    CorrectionSaved => (
        "Hasil terakhir penerbangan ini memuat koreksi strip adjustment.",
        "The last result of this flight was made with a strip correction."
    ),
    UseAdjust => ("Pakai strip adjustment", "Use strip adjustment"),
    Robust => ("Robust", "Robust"),
    Precise => ("Precise", "Precise"),
    NoteRobust => ("Untuk area dengan banyak jalur.", "For areas with many lines."),
    NotePrecise => (
        "Untuk koridor dengan jalur sedikit dan panjang.",
        "For corridors with a few long lines."
    ),
    RunSwitchesOn => (
        "Menyalakan strip adjustment lalu memproses.",
        "Switches strip adjustment on and processes."
    ),
    RemoveCorrection => ("Hapus koreksi", "Remove correction"),
    UseGcp => ("Pakai GCP (opsional)", "Use GCPs (optional)"),
    ReadingGcp => ("Membaca berkas GCP...", "Reading the GCP file..."),
    StripNeedTwo => (
        "Centang paling sedikit 2 jalur.",
        "Check at least 2 lines."
    ),
    StripGcpNotReady => (
        "Pilih berkas GCP yang bisa dibaca, atau hilangkan centang GCP.",
        "Choose a GCP file that can be read, or untick GCPs."
    ),
    StripResult => ("Hasil strip adjustment", "Strip adjustment result"),
    ResultOutdated => (
        "Hasil ini usang: pengaturan atau jalur sudah berubah, atau proses sesudahnya tidak selesai.",
        "This result is out of date: settings or lines changed, or a later run did not finish."
    ),
    KpiMean => ("Rerata |dz| antar jalur", "Mean |dz| between lines"),
    KpiRmse => ("RMSE antar jalur", "Strip RMSE"),
    KpiGcp => ("RMSE terhadap GCP", "GCP RMSE"),
    GcpTied => (
        "Adjustment mengikat tinggi ke GCP, jadi RMSE GCP sesudahnya bukan uji akurasi yang independen.",
        "The adjustment tied the height to the GCPs, so the GCP RMSE after it is no independent accuracy check."
    ),
    Figure => ("Angka", "Figure"),
    Before => ("Sebelum", "Before"),
    After => ("Sesudah", "After"),
    NoValue => ("tidak ada", "none"),
    OpenReport => ("Buka laporan", "Open report"),
    SaveReportAs => ("Simpan laporan", "Save report as"),
    ReportError => ("Laporan tidak bisa dibuka atau disimpan", "The report cannot be opened or saved"),
    ResetLine => ("Reset jalur", "Reset line"),
    LinesChanged => (
        "Jalur yang diproses sudah berubah sejak hasil ini dibuat. Nomor J di point cloud bisa berbeda.",
        "The processed lines changed since this result was made. The J numbers in the point cloud may differ."
    ),
    NotProcessed => ("Penerbangan tidak diproses", "Flights not processed"),
    PlanRun => ("akan diproses", "will be processed"),
    PlanCurrent => ("sudah sesuai, dilewati", "up to date, skipped"),
    PlanNoColour => ("tanpa warna", "no colour"),
    AllCurrent => (
        "Semua hasil berwarna sudah sesuai.",
        "Every coloured result is up to date."
    ),
    NothingCanRun => (
        "Tidak ada yang bisa diproses: lihat masalah di daftar.",
        "Nothing can be processed: see the problems in the list."
    ),
    NoRoom => (
        "Tidak cukup ruang di antara jalur di sebelahnya.",
        "Not enough room between the neighbouring lines."
    ),
    RemoveLineEdits => ("Hapus suntingan jalur", "Remove line edits"),
    WaitTracks => (
        "Menunggu trajektori selesai dimuat.",
        "Waiting for the trajectories to load."
    ),
    LinesFromPipeline => (
        "Tanpa trajektori di sini, jalur dideteksi sendiri saat diproses.",
        "Without a trajectory here, processing detects the lines itself."
    ),
    LoadingTrack => ("Memuat trajektori...", "Loading the trajectory..."),
    TrackError => ("Trajektori tidak bisa dibaca", "Cannot read the trajectory"),
    OpenResultFolder => ("Buka folder hasil", "Open result folder"),
    FolderError => ("Folder tidak bisa dibuka", "Cannot open the folder"),
    OutputSection => ("Folder keluaran", "Output folder"),
    PasteSection => ("Tambah lewat jalur folder", "Add by folder path"),
    Ready => ("Siap", "Ready"),
    ColorHeight => ("Tinggi", "Height"),
    ColorIntensity => ("Intensitas", "Intensity"),
    ColorLine => ("Jalur terbang", "Flight line"),
    ColorReturn => ("Nomor return", "Return number"),
    ColorRgb => ("RGB", "RGB"),
    PointTwoPx => ("2 px", "2 px"),
    PointOnePx => ("1 px", "1 px"),
    PointsShown => ("Titik tampil / total", "Points shown / total"),
    ViewerEmpty => (
        "Pilih penerbangan yang sudah selesai untuk melihat point cloud.",
        "Select a finished flight to see its point cloud."
    ),
    ViewerNoPoints => ("Berkas tidak berisi titik.", "The file has no points."),
    ViewerLoading => ("Memuat point cloud", "Loading point cloud"),
    ViewerError => ("Point cloud tidak bisa dibuka", "Cannot open the point cloud"),
    ViewerStopped => ("Pemuatan berhenti tak terduga.", "Loading stopped unexpectedly."),
    Timeline => ("Timeline jalur", "Line timeline"),
    ShowAll => ("Tampilkan semua", "Show all"),
    SnapToLines => ("Snap ke batas jalur", "Snap to line borders"),
    NotTaken => ("tidak diproses", "not processed"),
    HeightCleared => (
        "Tinggi dikosongkan: posisi yang ditempel tidak memuat tinggi.",
        "Height emptied: the pasted position has none."
    ),
    Back => ("Kembali", "Back"),
    Next => ("Lanjut", "Next"),
    FilterSbet => ("Berkas SBET", "SBET file"),
    NoBaseHeader => (
        "Berkas observasi base tidak bisa dibaca.",
        "The base observation file cannot be read."
    ),
    NoAntennaHeader => (
        "Header RINEX tidak memuat tinggi antena.",
        "The RINEX header holds no antenna height."
    ),
    AntennaSame => ("Sama dengan header RINEX", "Same as the RINEX header"),
    SpanShort => (
        "Peringatan: observasi base tidak mencakup seluruh penerbangan.",
        "Warning: the base observations do not cover the whole flight."
    ),
    SpanUnknown => (
        "Peringatan: rentang waktu observasi base tidak bisa diperiksa.",
        "Warning: the time span of the base observations could not be checked."
    ),
    AntennaBeside => (
        "Peringatan: header RINEX memuat offset antena ke timur/utara. SBET hanya memakai tinggi yang diketik.",
        "Warning: the RINEX header has an east/north antenna offset. The SBET only uses the typed height."
    ),
    HeaderSame => (
        "Peringatan: posisi sama persis dengan posisi di header RINEX, yang biasanya hanya perkiraan. Pakai koordinat hasil pengukuran titik base.",
        "Warning: the position is exactly the one in the RINEX header, which is usually only approximate. Use the surveyed coordinates of the base point."
    ),
    DatumNone => ("Tidak disebutkan", "Not stated"),
    TipDatum => (
        "Hanya keterangan: koordinat dipakai seperti diketik, tanpa transformasi, dan point cloud mewarisi datum itu.",
        "Information only: the coordinates are used as typed, nothing is transformed, and the point cloud inherits that datum."
    ),
    RtklibFound => ("Alat RTKLIB ditemukan.", "The RTKLIB tools were found."),
    RtklibMissing => (
        "Alat RTKLIB tidak ditemukan: isi folder RTKLIB di Pengaturan.",
        "The RTKLIB tools were not found: set the RTKLIB folder under Settings."
    ),
    OpenTrajectoryReport => ("Buka laporan trajektori", "Open trajectory report"),
    OpenError => ("Tidak bisa membuka berkas", "Cannot open the file"),
    Export => ("Ekspor LAS/LAZ", "Export LAS/LAZ"),
    NoteExport => (
        "Hasil penerbangan yang selesai disalin ke folder pilihan sebagai LAS atau LAZ. Hasil asli tidak diubah. LAS beberapa kali lebih besar daripada LAZ.",
        "The results of finished flights are written into the chosen folder as LAS or LAZ. The originals are not changed. LAS is several times larger than LAZ."
    ),
    ExportFlights => ("Penerbangan yang diekspor", "Flights to export"),
    NothingToExport => (
        "Belum ada hasil yang bisa diekspor.",
        "There is no result to export yet."
    ),
    ExportFormat => ("Format", "Format"),
    FormatLas => ("LAS (tanpa kompresi)", "LAS (not compressed)"),
    FormatLaz => ("LAZ (terkompresi)", "LAZ (compressed)"),
    TargetFolder => ("Folder tujuan (jalur lengkap)", "Target folder (full path)"),
    Overwrite => ("Timpa berkas yang sudah ada", "Overwrite existing files"),
    ExportStart => ("Ekspor", "Export"),
    MergeIntoOne => ("Gabungkan jadi satu berkas", "Merge into one file"),
    MergedName => ("Nama berkas (tanpa ekstensi)", "File name (without extension)"),
    MergedNameInvalid => (
        "Isi nama berkas yang sah.",
        "Enter a valid file name."
    ),
    NoteMerge => (
        "Beda tinggi antar penerbangan tidak dikoreksi.",
        "Differences in height between flights are not corrected."
    ),
    Exporting => ("Mengekspor", "Exporting"),
    ConfirmCloseExport => (
        "Ekspor masih berjalan. Hentikan dan tutup aplikasi?",
        "The export is still running. Stop it and close the application?"
    ),
    KeepExporting => ("Lanjutkan ekspor", "Keep exporting"),
}

pub fn flight_count(lang: Lang, n: usize) -> String {
    if n == 0 {
        return lang
            .pick("Belum ada penerbangan", "No flights yet")
            .to_owned();
    }
    let en = if n == 1 { "flight" } else { "flights" };
    format!("{n} {}", lang.pick("penerbangan", en))
}

pub fn segment_counts(lang: Lang, lines: usize, turns: usize, transits: usize) -> String {
    let count = |n: usize, id: &str, one: &str, many: &str| {
        format!("{n} {}", lang.pick(id, if n == 1 { one } else { many }))
    };
    [
        count(lines, "jalur", "survey line", "survey lines"),
        count(turns, "belokan", "turn", "turns"),
        count(transits, "transit", "transit", "transits"),
    ]
    .join(", ")
}

pub fn segment_name(lang: Lang, kind: SegmentKind, line: Option<u16>) -> String {
    let name = match kind {
        SegmentKind::Survey => lang.pick("Jalur", "Survey line"),
        SegmentKind::Turn => lang.pick("Belokan", "Turn"),
        SegmentKind::Transit => "Transit",
    };
    match line {
        Some(line) => format!("{name} {line}"),
        None => name.to_owned(),
    }
}

/// "J05" for a survey line, "T02" for a turn or transit.
pub fn track_name(kind: rustation_geo::SegmentKind, number: u16) -> String {
    let letter = if kind == rustation_geo::SegmentKind::Survey {
        'J'
    } else {
        'T'
    };
    format!("{letter}{number:02}")
}

pub fn duration_s(seconds: f64) -> String {
    format!("{seconds:.1} s")
}

pub fn length_m(metres: f64) -> String {
    if metres < 1000.0 {
        format!("{metres:.0} m")
    } else {
        format!("{:.2} km", metres / 1000.0)
    }
}

/// Hours, minutes and seconds.
pub fn hms(seconds: f64) -> String {
    let s = seconds.max(0.0) as u64;
    format!("{:02}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60)
}

/// "J05 · 92.0 s".
pub fn dimension(s: &TrackSegment) -> String {
    format!(
        "{} \u{b7} {}",
        track_name(s.kind, s.number),
        duration_s(seconds(s.t0, s.t1))
    )
}

/// What the user did to a segment, or nothing.
pub fn marks(lang: Lang, s: &TrackSegment) -> String {
    if s.edited {
        format!(", {}", Text::Edited.get(lang))
    } else {
        String::new()
    }
}

/// "J05 · 92.0 s · 08:15:02-08:16:34 GPST".
pub fn line_header(s: &TrackSegment) -> String {
    let of_day = |t: GpsTime| hms(t.week_sow().1.rem_euclid(86_400.0));
    format!(
        "{} \u{b7} {}-{} GPST",
        dimension(s),
        of_day(s.t0),
        of_day(s.t1)
    )
}

/// What a run without strip adjustment, or with it, takes of the `all` survey lines of
/// `flight`. A `done` flight is only run again on request.
pub fn processed_lines(
    lang: Lang,
    flight: &str,
    names: &[String],
    all: usize,
    adjust: bool,
    done: bool,
) -> String {
    let list = names.join(", ");
    let taken = match (adjust, names.len() < all, lang) {
        (true, _, Lang::Id) => format!(
            "Strip adjustment: jalur yang dicentang di dialognya diproses ({} dari {all})",
            names.len()
        ),
        (true, _, Lang::En) => format!(
            "Strip adjustment: the lines checked in its dialog are processed ({} of {all})",
            names.len()
        ),
        (false, true, Lang::Id) => {
            format!("Hanya jalur yang rentangnya diubah yang diproses: {list}")
        }
        (false, true, Lang::En) => format!("Only lines with a changed range are processed: {list}"),
        (false, false, Lang::Id) => format!("Semua jalur survei diproses ({all})"),
        (false, false, Lang::En) => format!("All survey lines are processed ({all})"),
    };
    let again = if done {
        lang.pick(
            "\nSudah selesai: perlu \"Proses lagi\".",
            "\nAlready done: it needs \"Process again\".",
        )
    } else {
        ""
    };
    format!("{flight}: {taken}{again}")
}

/// What became of the range of a line.
#[derive(Clone, Copy)]
pub enum RangeChange {
    /// The user's own range, of so many seconds.
    Saved(f64),
    /// The detected range again.
    Back,
    /// As much of the detected range as the neighbouring lines leave.
    BackPartly,
}

/// Said after the range of a line was changed or set back.
pub fn range_said(lang: Lang, name: &str, change: RangeChange, adjust: bool, done: bool) -> String {
    let s = match change {
        RangeChange::Saved(s) => s,
        RangeChange::Back => {
            let back = lang.pick(
                "rentang kembali ke batas deteksi",
                "range back to the detected one",
            );
            return format!("{name}: {back}");
        }
        RangeChange::BackPartly => {
            let back = lang.pick(
                "rentang kembali sejauh yang diizinkan jalur tetangga",
                "range back as far as the neighbouring lines allow",
            );
            return format!("{name}: {back}");
        }
    };
    let then = if done {
        lang.pick("perlu \"Proses lagi\"", "needs \"Process again\"")
    } else if adjust {
        lang.pick(
            "diproses bila dicentang di strip adjustment",
            "processed if checked in strip adjustment",
        )
    } else {
        lang.pick("jalur ini akan diproses", "this line will be processed")
    };
    format!(
        "{name}: {} {} {} ({then})",
        lang.pick("rentang", "range"),
        duration_s(s),
        lang.pick("disimpan", "saved")
    )
}

/// Said while a turn or a transit is shown.
pub fn not_a_line(lang: Lang, name: &str) -> String {
    match lang {
        Lang::Id => format!("{name} bukan jalur survei; jadikan jalur survei lewat menunya"),
        Lang::En => format!("{name} is not a survey line; its menu can make it one"),
    }
}

pub fn strip_result_of(lang: Lang, name: &str) -> String {
    format!("{}: {name}", Text::StripResult.get(lang))
}

pub fn gcp_points(lang: Lang, n: usize) -> String {
    let en = if n == 1 { "point" } else { "points" };
    format!("{n} {}", lang.pick("titik GCP", &format!("GCP {en}")))
}

/// "0.080 m → 0.030 m", a missing figure in words.
pub fn before_after(lang: Lang, change: Change) -> String {
    let metres = |v: Option<f64>| match v {
        Some(v) => format!("{v:.3} m"),
        None => Text::NoValue.get(lang).to_owned(),
    };
    format!(
        "{} \u{2192} {}",
        metres(change.before),
        metres(change.after)
    )
}

/// "-62%, lebih baik".
pub fn verdict(lang: Lang, change: Change) -> String {
    let Some(verdict) = change.verdict() else {
        return lang
            .pick("tidak bisa dibandingkan", "cannot be compared")
            .to_owned();
    };
    let word = match verdict {
        Verdict::Better => lang.pick("lebih baik", "better"),
        Verdict::Worse => lang.pick("lebih buruk", "worse"),
        Verdict::Unchanged => lang.pick("tetap", "unchanged"),
    };
    match change.percent() {
        Some(p) => format!("{p:+.0}%, {word}"),
        None => word.to_owned(),
    }
}

/// The name of a row of the result table; `lines` are the names of the processed lines in order.
pub fn strip_item(lang: Lang, item: Item, lines: &[String]) -> String {
    let line = |k: u16| {
        let name = usize::from(k).checked_sub(1).and_then(|k| lines.get(k));
        name.map_or_else(
            || format!("{} {k}", lang.pick("Jalur ke", "Line no.")),
            Clone::clone,
        )
    };
    let (id, en) = match item {
        Item::LineRmse(k) => return format!("{}: RMSE (m)", line(k)),
        Item::LinePairs(k) => {
            return format!("{}: {}", line(k), lang.pick("pasangan", "pairs"));
        }
        Item::Method => ("Metode", "Method"),
        Item::Pairs => ("Pasangan", "Pairs"),
        Item::StdAbs => ("Simpangan baku |dz| (m)", "Std |dz| (m)"),
        Item::Points => ("Titik ditulis", "Points written"),
        Item::Outliers => ("Titik outlier dibuang", "Outlier points removed"),
        Item::Iterations => ("Iterasi", "Iterations"),
        Item::Lines => ("Jalur yang disesuaikan", "Lines adjusted"),
        Item::Observations => ("Observasi", "Observations"),
        Item::RobustSigma => ("Sigma robust (m)", "Robust sigma (m)"),
        Item::GcpUsed => ("GCP dipakai untuk cek", "GCPs checked"),
        Item::GcpTie => ("GCP dipakai untuk ikatan tinggi", "GCPs tying the height"),
    };
    lang.pick(id, en).to_owned()
}

/// Why a flight is left out of a run.
pub fn blocked(lang: Lang, why: crate::edits::Blocked) -> &'static str {
    match why {
        crate::edits::Blocked::NoTrack => lang.pick(
            "trajektori tidak bisa dimuat, sehingga suntingan jalur tidak bisa dipakai. Muat ulang trajektori (klik penerbangannya) atau hapus suntingan jalurnya.",
            "the trajectory cannot be loaded, so the line edits cannot be used. Reload the trajectory (click the flight) or remove its line edits.",
        ),
        crate::edits::Blocked::OneLine => lang.pick(
            "strip adjustment butuh paling sedikit 2 jalur tercentang",
            "strip adjustment needs at least 2 checked lines",
        ),
        crate::edits::Blocked::NoLine => lang.pick(
            "tidak ada jalur survei yang akan diproses",
            "no survey line is left to process",
        ),
    }
}

pub fn lines_selected(lang: Lang, chosen: usize, all: usize) -> String {
    match lang {
        Lang::Id => format!("{chosen} dari {all} jalur dipilih"),
        Lang::En => format!("{chosen} of {all} lines chosen"),
    }
}

/// Screen reader name of the checkbox of a line.
pub fn process_line(lang: Lang, name: &str) -> String {
    format!("{} {name}", lang.pick("Proses", "Process"))
}

pub fn line_start(lang: Lang, name: &str) -> String {
    format!("{} {name}", lang.pick("Awal", "Start of"))
}

pub fn line_end(lang: Lang, name: &str) -> String {
    format!("{} {name}", lang.pick("Akhir", "End of"))
}

/// A count with a thousands separator: "5.000.000" or "5,000,000".
pub fn grouped(lang: Lang, n: u64) -> String {
    let digits = n.to_string();
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push_str(lang.pick(".", ","));
        }
        out.push(c);
    }
    out
}

/// "J05 · 92.0 s · 1.24 km".
pub fn track_tip(s: &TrackSegment) -> String {
    format!(
        "{} \u{b7} {} \u{b7} {}",
        track_name(s.kind, s.number),
        duration_s(seconds(s.t0, s.t1)),
        length_m(s.length_m)
    )
}

/// Tooltip and screen reader name of a segment on the timeline; `start` since the flight began.
pub fn track_detail(lang: Lang, s: &TrackSegment, start: f64) -> String {
    let kind = match s.kind {
        rustation_geo::SegmentKind::Survey => SegmentKind::Survey,
        rustation_geo::SegmentKind::Turn => SegmentKind::Turn,
        rustation_geo::SegmentKind::Transit => SegmentKind::Transit,
    };
    format!(
        "{} {}, {} {}{}",
        segment_name(lang, kind, None),
        track_tip(s),
        lang.pick("mulai", "start"),
        hms(start),
        marks(lang, s)
    )
}

/// Lines of the card of the active segment.
pub fn track_facts(lang: Lang, s: &TrackSegment, start: f64) -> [String; 3] {
    [
        format!(
            "{}: {}",
            lang.pick("Durasi", "Duration"),
            duration_s(seconds(s.t0, s.t1))
        ),
        format!(
            "{}: {}",
            lang.pick("Panjang", "Length"),
            length_m(s.length_m)
        ),
        format!("{}: {}", lang.pick("Mulai", "Start"), hms(start)),
    ]
}

pub fn playhead(lang: Lang, since_start: f64) -> String {
    format!(
        "{}: {}",
        lang.pick("Penanda waktu, sejak awal", "Time marker, since start"),
        hms(since_start)
    )
}

/// Time of day of the GPS clock, which is ahead of UTC by the leap seconds.
pub fn gps_time_of_day(lang: Lang, t: GpsTime) -> String {
    let (_, second_of_week) = t.week_sow();
    format!(
        "{} {}",
        lang.pick("Waktu GPS", "GPS time"),
        hms(second_of_week % 86_400.0)
    )
}

pub fn transit_group(lang: Lang, n: usize) -> String {
    format!("{} ({n})", lang.pick("Transit", "Transit"))
}

/// Error of the track of a flight.
pub fn track_error(lang: Lang, e: &crate::track::TrackError) -> String {
    use crate::track::TrackError;
    let why = match e {
        TrackError::Missing => file_missing(lang, "sbg"),
        TrackError::Multiple => file_multiple(lang, "sbg"),
        TrackError::Read(detail) => detail.clone(),
    };
    format!("{}: {why}", Text::TrackError.get(lang))
}

pub fn loading_track(lang: Lang, percent: u8) -> String {
    format!("{} {percent}%", Text::LoadingTrack.get(lang))
}

pub fn checking_files(lang: Lang, percent: u8) -> String {
    format!("{} {percent}%", Text::CheckingFiles.get(lang))
}

pub fn loading_cloud(lang: Lang, fraction: f32) -> String {
    format!("{} {:.0}%", Text::ViewerLoading.get(lang), fraction * 100.0)
}

pub fn processing_of(lang: Lang, i: usize, n: usize, percent: Option<f32>) -> String {
    let base = format!("{}: {}", Text::Processing.get(lang), flight_of(lang, i, n));
    match percent {
        Some(p) => format!("{base}, {p:.0}%"),
        None => base,
    }
}

/// Right end of the status bar.
pub fn status_points(lang: Lang, epsg: Option<u32>, points: Option<(usize, u64)>) -> String {
    let mut parts = Vec::new();
    if let Some(epsg) = epsg {
        parts.push(format!("EPSG:{epsg}"));
    }
    if let Some((shown, total)) = points {
        parts.push(format!(
            "{}: {} / {}",
            Text::PointsShown.get(lang),
            grouped(lang, shown as u64),
            grouped(lang, total)
        ));
    }
    parts.join("   ")
}

/// Which trajectory the settings `v` of a flight use. A file is named, without its folder.
pub fn trajectory_name(lang: Lang, v: &Values) -> String {
    match options::get(v, Field::Source) {
        "file" => {
            let path = std::path::Path::new(options::get(v, Field::SbetFile));
            let name = path.file_name().unwrap_or_default().to_string_lossy();
            format!("SBET {name}")
        }
        "own" => lang
            .pick("SBET (dihitung saat Proses)", "SBET (made when processing)")
            .to_owned(),
        _ => ".sbg (EKF)".to_owned(),
    }
}

/// What a datum of the SBET wizard is.
pub fn datum_about(lang: Lang, datum: &str) -> &'static str {
    let (id, en) = match datum {
        "WGS84 (G2139)" => (
            "Realisasi WGS 84 saat ini; setara ITRF2014 pada tingkat sentimeter.",
            "The current WGS 84 realisation; agrees with ITRF2014 to centimetres.",
        ),
        "ITRF2020" => (
            "Kerangka global terbaru dari IERS; umum untuk CORS dan PPP terkini.",
            "The newest global frame of the IERS; usual for current CORS and PPP.",
        ),
        "ITRF2014" | "ITRF2008" => (
            "Kerangka global terdahulu; pakai bila koordinat titik base diterbitkan di sana.",
            "An earlier global frame; choose it when the base point was published in it.",
        ),
        "SRGI2013" => (
            "Sistem referensi resmi Indonesia (BIG), ITRF2008 epoch 2012.0.",
            "The official Indonesian reference (BIG), ITRF2008 at epoch 2012.0.",
        ),
        "DGN95" => (
            "Datum nasional Indonesia sebelum SRGI2013.",
            "The Indonesian national datum before SRGI2013.",
        ),
        _ => ("Datum tidak dicatat.", "No datum is recorded."),
    };
    lang.pick(id, en)
}

/// Why a chosen SBET file is not used.
pub fn sbet_refused(lang: Lang, name: &str, why: &SbetRefusal) -> String {
    match why {
        SbetRefusal::Unreadable => format!(
            "{name}: {}",
            lang.pick(
                "bukan berkas SBET yang bisa dipakai.",
                "not an SBET file that can be used."
            )
        ),
        SbetRefusal::NoFlight => format!(
            "{name}: {}",
            lang.pick(
                "tidak bisa dicocokkan, berkas .sbg penerbangan ini tidak terbaca.",
                "cannot be checked, the .sbg file of this flight cannot be read."
            )
        ),
        SbetRefusal::Coverage(share) => {
            let percent = (share * 100.0).floor();
            match lang {
                Lang::Id => format!(
                    "{name} hanya mencakup {percent}% waktu penerbangan ini (penerbangan lain?). Paling sedikit {}%.",
                    LOW_COVERAGE * 100.0
                ),
                Lang::En => format!(
                    "{name} covers only {percent}% of this flight's time (another flight?). At least {}% is needed.",
                    LOW_COVERAGE * 100.0
                ),
            }
        }
    }
}

pub fn sbet_count(lang: Lang, made: usize, failed: usize) -> String {
    match lang {
        Lang::Id => format!("{made} SBET selesai, {failed} gagal."),
        Lang::En => format!("{made} SBET made, {failed} failed."),
    }
}

/// Rows of the info card, the title first. From the track and the report of the flight only:
/// never coordinates, calibration values or serial numbers.
pub fn info_rows(
    lang: Lang,
    name: &str,
    trajectory: &str,
    track: Option<&Track>,
    report: &[String],
    shown: Option<usize>,
    results: Option<usize>,
) -> Vec<(String, String)> {
    let value = |key: &str| {
        report
            .iter()
            .rev()
            .find_map(|l| l.strip_prefix(key)?.strip_prefix(": "))
    };
    let mut rows = vec![(String::new(), name.to_owned())];
    let mut row = |id: &str, en: &str, value: String| {
        rows.push((format!("{}:", lang.pick(id, en)), value));
    };
    if let Some(t) = track {
        row("Durasi", "Duration", hms(t.duration_s()));
        row("Panjang", "Length", length_m(t.length_m()));
        let (min, max) = t.bounds();
        let range = format!("0 .. {:.0} m", max[2] - min[2]);
        row("Rentang tinggi", "Height range", range);
        let of = |survey| {
            t.segments
                .iter()
                .filter(|s| s.number > 0)
                .filter(|s| (s.kind == rustation_geo::SegmentKind::Survey) == survey)
                .count()
        };
        let counts = format!("{} / {}", of(true), of(false));
        row(
            "Jalur / belokan dan transit",
            "Lines / turns and transits",
            counts,
        );
    }
    if let Some(n) = value("points_written") {
        let n = n
            .parse()
            .map_or_else(|_| n.to_owned(), |n| grouped(lang, n));
        row("Titik diproses", "Points processed", n);
    }
    if let Some(n) = value("outliers_removed") {
        let n = n
            .parse()
            .map_or_else(|_| n.to_owned(), |n| grouped(lang, n));
        row("Titik outlier dibuang", "Outlier points removed", n);
    }
    if let Some(n) = shown {
        row("Titik tampil", "Points shown", grouped(lang, n as u64));
    }
    if !trajectory.is_empty() {
        row(
            "Sumber trajektori",
            "Trajectory source",
            trajectory.to_owned(),
        );
    }
    if let Some(v) = value("calibration") {
        let v = match v {
            "flight" => lang.pick("folder penerbangan", "flight folder"),
            "user" => lang.pick("folder pilihan", "chosen folder"),
            other => other,
        };
        row("Sumber kalibrasi", "Calibration source", v.to_owned());
    }
    if let (Some(before), Some(after)) = (value("strip_before_rmse_dz_m"), value("strip_rmse_dz_m"))
    {
        let rmse = format!("{before} \u{2192} {after} m");
        row("RMSE strip", "Strip RMSE", rmse);
    }
    // the report's CRS is that of the result; the track is moved into it when it can be
    match (value("crs"), track) {
        (Some(crs), _) => row("CRS", "CRS", crs.to_owned()),
        (None, Some(t)) => row("CRS", "CRS", format!("EPSG:{}", t.epsg)),
        (None, None) => {}
    }
    if let Some(n) = results {
        row("Berkas hasil", "Result files", n.to_string());
    }
    rows
}

/// Minutes and seconds.
pub fn clock(seconds: f64) -> String {
    let s = seconds.max(0.0).round() as u64;
    format!("{}:{:02}", s / 60, s % 60)
}

/// Tooltip and screen reader name of a segment; `start` counts from the first point.
pub fn segment_detail(lang: Lang, name: &str, start: f64, duration: f64, points: usize) -> String {
    let en = if points == 1 { "point" } else { "points" };
    format!(
        "{name}, {} {}, {} {}, {points} {}",
        lang.pick("mulai", "start"),
        clock(start),
        lang.pick("durasi", "duration"),
        clock(duration),
        lang.pick("titik", en)
    )
}

pub fn showing(lang: Lang, detail: &str) -> String {
    format!("{}: {detail}", lang.pick("Ditampilkan", "Showing"))
}

pub fn open_named(lang: Lang, name: &str) -> String {
    format!("{}: {name}", lang.pick("Buka", "Open"))
}

pub fn saved_projects(lang: Lang, n: usize) -> String {
    let en = if n == 1 { "project" } else { "projects" };
    format!(
        "{n} {}",
        lang.pick("proyek tersimpan", &format!("saved {en}"))
    )
}

pub fn remove_recent(lang: Lang) -> &'static str {
    lang.pick(
        "Hapus dari daftar (folder tidak dihapus)",
        "Remove from list (folder is not deleted)",
    )
}

pub fn menu_of(lang: Lang, name: &str) -> String {
    format!("{}: {name}", lang.pick("Menu", "Menu"))
}

/// "Changed 2026-12-22 08:15 UTC". Local time would need a new dependency, so it says UTC.
pub fn changed(lang: Lang, at: SystemTime) -> String {
    format!("{} {}", lang.pick("Diubah", "Changed"), utc(at))
}

/// Date and time in the proleptic Gregorian calendar (H. Hinnant, `civil_from_days`). A time
/// before 1970 is shown as 1970.
fn utc(at: SystemTime) -> String {
    let secs = at.duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs());
    let (days, rest) = (secs / 86_400, secs % 86_400);
    // days since 0000-03-01
    let z = days + 719_468;
    let doe = z % 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = z / 146_097 * 400 + yoe + u64::from(month <= 2);
    format!(
        "{year:04}-{month:02}-{day:02} {:02}:{:02} UTC",
        rest / 3600,
        rest / 60 % 60
    )
}

/// "2026-12-22 08:15", or "-" when unknown.
pub fn flight_time(date: Option<Stamp>) -> String {
    date.map_or_else(
        || "-".to_owned(),
        |d| {
            format!(
                "{:04}-{:02}-{:02} {:02}:{:02}",
                d.year, d.month, d.day, d.hour, d.minute
            )
        },
    )
}

pub fn size(bytes: u64) -> String {
    let (unit, name) = if bytes >= 1_000_000_000 {
        (1e9, "GB")
    } else {
        (1e6, "MB")
    };
    format!("{:.1} {name}", bytes as f64 / unit)
}

pub fn checked_flights(lang: Lang, n: usize) -> String {
    match lang {
        Lang::Id => format!("{n} penerbangan dicentang"),
        Lang::En if n == 1 => "1 flight checked".to_owned(),
        Lang::En => format!("{n} flights checked"),
    }
}

pub fn scan_capped(lang: Lang, n: usize) -> String {
    match lang {
        Lang::Id => format!(
            "Pemindaian berhenti setelah {n} folder: daftar mungkin tidak lengkap. Pilih folder data yang lebih sempit."
        ),
        Lang::En => format!(
            "The scan stopped after {n} folders: the list may be incomplete. Choose narrower data folders."
        ),
    }
}

pub fn remove_data_folder(lang: Lang, path: &str) -> String {
    format!("{}: {path}", Text::RemoveFromList.get(lang))
}

pub fn calibration_of(lang: Lang, flight: &str) -> String {
    format!(
        "{} {flight}",
        lang.pick("Berkas bawaan dari penerbangan", "Default files of flight")
    )
}

pub fn project_folder(lang: Lang, path: &str) -> String {
    format!("{}: {path}", lang.pick("Folder proyek", "Project folder"))
}

pub fn own_calibration_in_use(lang: Lang, flight: &str) -> String {
    match lang {
        Lang::Id => format!("Penerbangan {flight} memakai kalibrasi sendiri"),
        Lang::En => format!("Flight {flight} uses its own calibration"),
    }
}

pub fn own_colour_in_use(lang: Lang, flight: &str) -> String {
    match lang {
        Lang::Id => format!(
            "Penerbangan {flight} memakai pengaturan pewarnaan sendiri: berkas kameranya diatur di Pewarnaan"
        ),
        Lang::En => format!(
            "Flight {flight} uses its own colouring settings: its camera file is set under Colouring"
        ),
    }
}

pub fn camera_number(lang: Lang, i: usize) -> String {
    format!("{} {i}", Text::PageCamera.get(lang))
}

/// An error of reading a calibration; `detail` holds key paths, never values or file names.
pub fn calibration_error(lang: Lang, detail: &str) -> String {
    format!(
        "{}: {detail}",
        lang.pick("Tidak bisa dibaca", "Cannot be read")
    )
}

/// `text` with its middle replaced by an ellipsis so that `keep` characters of it remain.
pub fn elide_middle(text: &str, keep: usize) -> String {
    let n = text.chars().count();
    if n <= keep {
        return text.to_owned();
    }
    let head: String = text.chars().take(keep / 2).collect();
    let tail: String = text.chars().skip(n - (keep - keep / 2)).collect();
    format!("{head}\u{2026}{tail}")
}

/// What a joint run is doing.
pub fn phase(phase: Phase) -> Text {
    match phase {
        Phase::Collect => Text::PhaseCollect,
        Phase::Adjust => Text::PhaseAdjust,
        Phase::Write => Text::PhaseWrite,
        Phase::Report => Text::PhaseReport,
        Phase::Clean => Text::PhaseClean,
    }
}

pub fn solved_together(lang: Lang, flights: &str) -> String {
    format!(
        "{} {flights} {}",
        Text::SolvedTogether.get(lang),
        lang.pick("penerbangan", "flights")
    )
}

pub fn strip_report_at(lang: Lang, path: &str) -> String {
    format!(
        "{} {path}",
        lang.pick("Laporan strip adjustment:", "Strip adjustment report:")
    )
}

pub fn joint_report(lang: Lang, path: &str) -> String {
    format!(
        "{} {path}",
        lang.pick("Laporan gabungan:", "Combined report:")
    )
}

pub fn no_joint_report(lang: Lang, why: &str) -> String {
    let base = lang.pick(
        "Laporan gabungan tidak bisa dibuat. Hasil tiap penerbangan tetap lengkap.",
        "The combined report could not be made. The result of each flight is complete.",
    );
    format!("{base} {why}").trim_end().to_owned()
}

pub fn flight_of(lang: Lang, i: usize, n: usize) -> String {
    format!(
        "{} {i} {} {n}",
        lang.pick("Penerbangan", "Flight"),
        lang.pick("dari", "of")
    )
}

pub fn elapsed(lang: Lang, seconds: u64) -> String {
    format!(
        "{}: {:02}:{:02}:{:02}",
        lang.pick("Waktu berjalan", "Elapsed time"),
        seconds / 3600,
        seconds / 60 % 60,
        seconds % 60
    )
}

pub fn process_again(lang: Lang, name: &str) -> String {
    format!("{}: {name}", lang.pick("Proses lagi", "Process again"))
}

pub fn result_of(lang: Lang, name: &str) -> String {
    format!("{} {name}", lang.pick("Hasil", "Result"))
}

pub fn remove_flight(lang: Lang, name: &str) -> String {
    format!(
        "{}: {name}",
        lang.pick("Hapus dari daftar", "Remove from list")
    )
}

pub fn confirm_remove(lang: Lang, name: &str) -> String {
    match lang {
        Lang::Id => format!("Hapus {name} dari daftar? Berkas di disk tidak dihapus."),
        Lang::En => format!("Remove {name} from the list? No file on disk is deleted."),
    }
}

/// Tooltip of "Run" on the colour page.
pub fn runs_colour(lang: Lang, name: &str) -> String {
    match lang {
        Lang::Id => format!("Memproses ulang {name} dengan warna."),
        Lang::En => format!("Processes {name} again, with colour."),
    }
}

pub fn runs_colour_flights(lang: Lang, n: usize) -> String {
    match lang {
        Lang::Id => format!("Memproses {n} penerbangan dengan warna."),
        Lang::En => format!("Processes {n} flights with colour."),
    }
}

pub fn stopped_by(lang: Lang, name: &str) -> String {
    match lang {
        Lang::Id => format!("disesuaikan bersama {name}, yang tidak bisa diproses"),
        Lang::En => format!("adjusted together with {name}, which cannot be processed"),
    }
}

/// What is wrong with a flight folder.
pub fn issue(lang: Lang, issue: Issue) -> String {
    match issue {
        Issue::Unreadable => folder_unreadable(lang),
        Issue::Missing(kind) => file_missing(lang, kind),
        Issue::Multiple(kind) => file_multiple(lang, kind),
    }
}

pub fn own_colour(lang: Lang, name: &str) -> String {
    format!(
        "{} {name}",
        lang.pick(
            "Pengaturan pewarnaan sendiri untuk",
            "Own colouring settings for"
        )
    )
}

pub fn not_deleted(lang: Lang, path: &str) -> String {
    format!(
        "{} {path}",
        lang.pick(
            "Folder yang belum selesai tidak bisa dihapus dan dapat memuat posisi base. Hapus sendiri:",
            "An unfinished folder could not be deleted and may hold the base position. Delete it yourself:"
        )
    )
}

pub fn earlier_result(lang: Lang, name: &str) -> String {
    format!(
        "{} {name}",
        lang.pick(
            "Hasil di bawah dari proses sebelumnya yang selesai, di folder",
            "The result below is from the earlier finished run, in folder"
        )
    )
}

pub fn result_kept(lang: Lang, path: &str) -> String {
    format!(
        "{} {path}",
        lang.pick(
            "Hasil lengkap tetapi folder tidak bisa diganti nama. Hasil ada di",
            "The result is complete but its folder could not be renamed. It is in"
        )
    )
}

pub fn field_label(lang: Lang, field: Field) -> &'static str {
    use Field::*;
    let (id, en) = match field {
        Source => ("Sumber trajektori", "Trajectory source"),
        Lat => ("Lintang base (latitude)", "Base latitude"),
        Lon => ("Bujur base (longitude)", "Base longitude"),
        Height => ("Tinggi base (meter)", "Base height (metres)"),
        HeightType => ("Jenis tinggi", "Height type"),
        Geoid => ("Sumber geoid N", "Geoid N source"),
        GeoidN => ("Geoid N (meter)", "Geoid N (metres)"),
        Antenna => ("Sumber tinggi antena", "Antenna height source"),
        AntennaH => ("Tinggi antena (meter)", "Antenna height (metres)"),
        BaseObs => (
            "Berkas observasi base (jalur lengkap, opsional)",
            "Base observation file (full path, optional)",
        ),
        Snr => ("SNR mask", "SNR mask"),
        SnrValue => ("SNR mask (dB-Hz)", "SNR mask (dB-Hz)"),
        SbetFile => ("Berkas SBET (jalur lengkap)", "SBET file (full path)"),
        Datum => ("Datum koordinat base", "Datum of the base position"),
        BaseName => ("Nama BM", "Benchmark name"),
        CalibFolder => (
            "Berkas kalibrasi LiDAR (jalur lengkap, opsional)",
            "LiDAR calibration file (full path, optional)",
        ),
        Override => ("Penimpaan nilai kalibrasi", "Calibration overrides"),
        OverrideFile => (
            "Berkas penimpaan (jalur lengkap)",
            "Override file (full path)",
        ),
        LidarBoresightX => ("Boresight LiDAR X (derajat)", "LiDAR boresight X (degrees)"),
        LidarBoresightY => ("Boresight LiDAR Y (derajat)", "LiDAR boresight Y (degrees)"),
        LidarBoresightZ => ("Boresight LiDAR Z (derajat)", "LiDAR boresight Z (degrees)"),
        LidarLeverX => ("Lever arm LiDAR X (meter)", "LiDAR lever arm X (metres)"),
        LidarLeverY => ("Lever arm LiDAR Y (meter)", "LiDAR lever arm Y (metres)"),
        LidarLeverZ => ("Lever arm LiDAR Z (meter)", "LiDAR lever arm Z (metres)"),
        // never shown
        CameraIndex => return field.key(),
        CameraBoresightX => (
            "Boresight kamera X (derajat)",
            "Camera boresight X (degrees)",
        ),
        CameraBoresightY => (
            "Boresight kamera Y (derajat)",
            "Camera boresight Y (degrees)",
        ),
        CameraBoresightZ => (
            "Boresight kamera Z (derajat)",
            "Camera boresight Z (degrees)",
        ),
        CameraLeverX => ("Lever arm kamera X (meter)", "Camera lever arm X (metres)"),
        CameraLeverY => ("Lever arm kamera Y (meter)", "Camera lever arm Y (metres)"),
        CameraLeverZ => ("Lever arm kamera Z (meter)", "Camera lever arm Z (metres)"),
        CameraF => ("Intrinsik f", "Intrinsic f"),
        CameraPx => ("Intrinsik px", "Intrinsic px"),
        CameraPy => ("Intrinsik py", "Intrinsic py"),
        CameraS => ("Intrinsik s", "Intrinsic s"),
        CameraA => ("Intrinsik a", "Intrinsic a"),
        CameraK1 => ("Distorsi k1", "Distortion k1"),
        CameraK2 => ("Distorsi k2", "Distortion k2"),
        CameraK3 => ("Distorsi k3", "Distortion k3"),
        CameraT1 => ("Distorsi t1", "Distortion t1"),
        CameraT2 => ("Distorsi t2", "Distortion t2"),
        Gcp => (
            "Berkas GCP (jalur lengkap, opsional)",
            "GCP file (full path, optional)",
        ),
        Adjust => ("Strip adjustment", "Strip adjustment"),
        AdjustMethod => ("Metode", "Method"),
        RemoveOutliers => (
            "Hapus titik outlier saat proses",
            "Remove outlier points when processing",
        ),
        ScanAngle => (
            "Batas sudut pindai (derajat, opsional)",
            "Scan angle limit (degrees, optional)",
        ),
        ColorSource => ("Sumber warna point cloud", "Source of the point colour"),
        PhotoFolder => (
            "Folder foto udara (jalur lengkap, opsional)",
            "Aerial photo folder (full path, optional)",
        ),
        CameraFolder => (
            "Berkas kalibrasi kamera (jalur lengkap, opsional)",
            "Camera calibration file (full path, optional)",
        ),
        PhotoLatency => (
            "Latensi foto (detik, opsional)",
            "Photo latency (seconds, optional)",
        ),
        OrthoFile => (
            "Berkas ortomosaik GeoTIFF (jalur lengkap)",
            "Orthomosaic GeoTIFF file (full path)",
        ),
    };
    match lang {
        Lang::Id => id,
        Lang::En => en,
    }
}

pub fn problem(lang: Lang, problem: Problem) -> String {
    let text = match problem {
        Problem::Required => ("wajib diisi", "is required"),
        Problem::NotNumber => (
            "bukan angka (desimal memakai titik)",
            "is not a number (use a decimal point)",
        ),
        Problem::NotCoordinate => (
            "tidak terbaca sebagai koordinat untuk kolom ini",
            "cannot be read as a coordinate for this field",
        ),
        Problem::Range(lo, hi) => {
            return match lang {
                Lang::Id => format!("harus antara {lo} dan {hi}"),
                Lang::En => format!("must be between {lo} and {hi}"),
            };
        }
        Problem::Above(limit) => {
            return match lang {
                Lang::Id => format!("harus lebih besar dari {limit}"),
                Lang::En => format!("must be greater than {limit}"),
            };
        }
        Problem::AllThree => (
            "isi ketiga angka (X, Y, Z) atau kosongkan semua",
            "fill all three numbers (X, Y, Z) or none",
        ),
        Problem::AllSix => (
            "isi keenam nilai LiDAR (boresight dan lever arm) atau kosongkan semua",
            "fill all six LiDAR values (boresight and lever arm) or none",
        ),
        Problem::Unreadable => (
            "tidak bisa dibaca (bukan teks, atau lebih dari 1 MiB)",
            "cannot be read (not a text file, or over 1 MiB)",
        ),
        Problem::Gcp(GcpError::BadHeader) => (
            "baris pertama harus persis: ID X Y Z",
            "the first line must be exactly: ID X Y Z",
        ),
        Problem::Gcp(GcpError::Empty) => ("tidak memuat satu pun GCP", "holds no GCP"),
        Problem::Gcp(GcpError::BadColumns { line }) => {
            return match lang {
                Lang::Id => format!("baris {line} harus berisi 4 kolom"),
                Lang::En => format!("line {line} needs 4 columns"),
            };
        }
        Problem::Gcp(GcpError::BadNumber { line }) => {
            return match lang {
                Lang::Id => format!("baris {line} memuat nilai yang bukan angka"),
                Lang::En => format!("line {line} holds a value that is not a number"),
            };
        }
        Problem::NothingTyped => (
            "belum ada nilai yang diketik",
            "no value has been typed yet",
        ),
        Problem::NotFullPath => ("bukan jalur lengkap", "is not a full path"),
        Problem::NotFile => ("berkas tidak ditemukan", "file not found"),
        Problem::NotFolder => ("folder tidak ditemukan", "folder not found"),
        Problem::NotTiff => (
            "harus berkas .tif atau .tiff",
            "must be a .tif or .tiff file",
        ),
        Problem::NotOneCamera => (
            "folder harus berisi tepat satu berkas .camera",
            "the folder must hold exactly one .camera file",
        ),
        Problem::NoJpg => (
            "folder tidak memuat satu pun berkas .jpg",
            "the folder holds no .jpg file",
        ),
        Problem::SharedPhotos => (
            "folder yang sama dipakai penerbangan lain, padahal foto milik satu penerbangan; nyalakan pengaturan pewarnaan sendiri untuk penerbangan ini dan isi folder fotonya di sana",
            "another flight uses the same folder, but photos belong to one flight; switch on this flight's own colouring settings and set its photo folder there",
        ),
        Problem::NoPhotos => (
            "penerbangan ini tidak punya folder EmbeddedCameraPhotos berisi berkas .jpg; nyalakan pengaturan pewarnaan sendiri untuk penerbangan ini dan isi folder fotonya di sana",
            "this flight has no EmbeddedCameraPhotos folder with .jpg files; switch on this flight's own colouring settings and set its photo folder there",
        ),
        Problem::NoCameraCalib => (
            "penerbangan ini tidak punya folder calibration/Camera berisi satu berkas .camera; pilih berkasnya di Pengaturan > Kamera",
            "this flight has no calibration/Camera folder with one .camera file; choose the file under Settings > Camera",
        ),
        Problem::SbetUnreadable => (
            "tidak bisa dibaca sebagai SBET",
            "cannot be read as an SBET file",
        ),
        Problem::SbetNoCoverage => (
            "tidak mencakup waktu penerbangan ini sama sekali (berkas penerbangan lain?)",
            "covers none of this flight's time (the file of another flight?)",
        ),
        Problem::NoBaseObs => (
            "tidak ada berkas observasi RINEX di folder penerbangan; pilih berkasnya",
            "the flight folder has no RINEX observation file; choose one",
        ),
        Problem::ManyBaseObs => (
            "folder penerbangan memuat lebih dari satu berkas observasi RINEX; pilih salah satu",
            "the flight folder holds more than one RINEX observation file; choose one",
        ),
        Problem::ManySharedBaseObs => (
            "lebih dari satu berkas observasi RINEX dari penerbangan lain cocok; pilih salah satu",
            "more than one RINEX observation file of the other flights fits; choose one",
        ),
        Problem::LatSign(true) => (
            "seharusnya negatif (selatan) menurut header RINEX",
            "should be negative (south) according to the RINEX header",
        ),
        Problem::LatSign(false) => (
            "seharusnya positif (utara) menurut header RINEX",
            "should be positive (north) according to the RINEX header",
        ),
        Problem::LonSign(true) => (
            "seharusnya negatif (barat) menurut header RINEX",
            "should be negative (west) according to the RINEX header",
        ),
        Problem::LonSign(false) => (
            "seharusnya positif (timur) menurut header RINEX",
            "should be positive (east) according to the RINEX header",
        ),
    };
    lang.pick(text.0, text.1).to_owned()
}

/// "Latitude should be negative ...": the label and the problem read as one sentence for the sign
/// problems.
fn sentence(problem: Problem) -> bool {
    matches!(problem, Problem::LatSign(_) | Problem::LonSign(_))
}

/// A sign the header contradicts and the flight area does not confirm: not blocking.
pub fn sign_doubt(lang: Lang, field: Field, why: Problem) -> String {
    let what = field_problem(lang, field, why);
    match lang {
        Lang::Id => format!(
            "Peringatan: {what}, tetapi area terbang tidak membuktikannya. Periksa tandanya."
        ),
        Lang::En => {
            format!("Warning: {what}, but the flight area does not confirm it. Check the sign.")
        }
    }
}

pub fn far_from_header(lang: Lang, metres: f64) -> String {
    let km = metres / 1000.0;
    match lang {
        Lang::Id => format!("Peringatan: {km:.1} km dari posisi di header RINEX."),
        Lang::En => format!("Warning: {km:.1} km from the position in the RINEX header."),
    }
}

pub fn same_folder_name(lang: Lang, flights: &[&str]) -> String {
    let flights = flights.join(", ");
    match lang {
        Lang::Id => format!(
            "Nama folder sama ({flights}): hasil hanya dibedakan akhiran seperti _2. Beri nama folder berbeda, lalu tambahkan ulang."
        ),
        Lang::En => format!(
            "Same folder name ({flights}): the results differ only by an ending like _2. Rename a folder and add it again."
        ),
    }
}

pub fn like_project(lang: Lang, project: &str) -> String {
    let start = format!("{project}_combined");
    match lang {
        Lang::Id => {
            format!("Sama dengan nama proyek: nama laporan strip gabungan diawali {start}.")
        }
        Lang::En => format!(
            "Same as the project name: the name of the combined strip report starts with {start}."
        ),
    }
}

pub fn flight_apart(lang: Lang, metres: f64) -> String {
    let km = metres / 1000.0;
    match lang {
        Lang::Id => {
            format!("Terpisah {km:.1} km dari penerbangan lain. Periksa apakah folder ini benar.")
        }
        Lang::En => {
            format!("{km:.1} km apart from the other flights. Check that this is the right folder.")
        }
    }
}

pub fn baseline(lang: Lang, metres: f64, long: bool) -> String {
    let km = metres / 1000.0;
    let note = if long {
        lang.pick(
            ": terlalu jauh untuk PPK yang baik (di atas 30 km)",
            ": too long for good PPK (above 30 km)",
        )
    } else {
        ""
    };
    format!(
        "{}: {km:.1} km{note}",
        lang.pick("Baseline ke area terbang", "Baseline to the flight area")
    )
}

pub fn coverage(lang: Lang, share: f64, low: bool) -> String {
    let percent = (share * 100.0).floor();
    let all = match lang {
        Lang::Id => format!("SBET mencakup {percent}% waktu penerbangan."),
        Lang::En => format!("The SBET covers {percent}% of the flight's time."),
    };
    if !low {
        return all;
    }
    let hint = lang.pick(
        "Periksa berkasnya: titik di luar waktu itu tidak ditulis.",
        "Check the file: points outside that time are not written.",
    );
    format!("{all} {hint}")
}

/// The base file a flight takes from the folder of another one.
pub fn shared_base(lang: Lang, file: &str, folder: &str) -> String {
    format!(
        "{}: {file} (folder {folder})",
        lang.pick(
            "Berkas base dari penerbangan lain",
            "Base file from another flight"
        )
    )
}

pub fn antenna_header(lang: Lang, metres: f64) -> String {
    format!(
        "{}: {metres:.4} m",
        lang.pick("Tinggi antena di header", "Antenna height in the header")
    )
}

pub fn antenna_differs(lang: Lang, metres: f64) -> String {
    format!(
        "{}: {metres:.4} m",
        lang.pick(
            "Berbeda dari header RINEX, yang menulis",
            "Differs from the RINEX header, which says"
        )
    )
}

pub fn export_done(lang: Lang, name: &str, bytes: u64) -> String {
    format!("{name}: {} ({})", lang.pick("selesai", "done"), size(bytes))
}

pub fn export_failed(lang: Lang, name: &str, why: &str) -> String {
    format!("{name}: {}: {why}", lang.pick("gagal", "failed"))
}

pub fn export_same(lang: Lang, name: &str) -> String {
    export_failed(
        lang,
        name,
        lang.pick(
            "folder tujuan adalah folder hasil itu sendiri; berkas sumber tidak ditimpa",
            "the target is the result itself; the source file is not overwritten",
        ),
    )
}

pub fn export_cancelled(lang: Lang, name: &str) -> String {
    format!("{name}: {}", Text::StateCancelled.get(lang))
}

/// "label: problem".
pub fn field_problem(lang: Lang, field: Field, why: Problem) -> String {
    // without the "(full path, optional)" kind of hint
    let label = field_label(lang, field);
    let label = label.split_once(" (").map_or(label, |(name, _)| name);
    let join = if sentence(why) { " " } else { ": " };
    format!("{label}{join}{}", problem(lang, why))
}

/// The application's own reasons translated; those of the system stay in English.
pub fn file_error(lang: Lang, e: &FileError) -> String {
    let reason = match &e.reason {
        Reason::NotFullPath => lang.pick("bukan jalur lengkap", "not a full path"),
        Reason::NotUnicode => lang.pick(
            "jalur bukan Unicode yang sah",
            "the path is not valid Unicode",
        ),
        Reason::ProjectExists => lang.pick(
            "sudah ada proyek di folder ini",
            "a project already exists here",
        ),
        Reason::ProjectVersion => lang.pick(
            "versi berkas proyek tidak didukung",
            "unsupported project file version",
        ),
        Reason::NoProject => lang.pick(
            "tidak ada proyek RUSTATION di sini",
            "there is no RUSTATION project here",
        ),
        Reason::BadKey(key) => {
            return format!(
                "{}: {key}: {}",
                e.path.display(),
                lang.pick("tidak ada atau jenisnya salah", "missing or wrong type")
            );
        }
        Reason::NotStorable => lang.pick(
            "tidak disimpan: ada teks yang tidak bisa disimpan atau berkas terlalu besar",
            "not saved: a text cannot be stored or the file is too large",
        ),
        Reason::Other(other) => other,
    };
    format!("{}: {reason}", e.path.display())
}

pub fn status(lang: Lang, state: Text) -> String {
    format!("Status: {}", state.get(lang))
}

pub fn file_missing(lang: Lang, kind: &str) -> String {
    format!(
        "{} .{kind} {}",
        lang.pick("Masalah: berkas", "Problem: the"),
        lang.pick("tidak ada", "file is missing")
    )
}

pub fn file_multiple(lang: Lang, kind: &str) -> String {
    format!(
        "{} .{kind}{}",
        lang.pick(
            "Masalah: ada lebih dari satu berkas",
            "Problem: more than one"
        ),
        lang.pick("", " file")
    )
}

pub fn folder_unreadable(lang: Lang) -> String {
    lang.pick(
        "Masalah: folder tidak bisa dibaca",
        "Problem: the folder cannot be read",
    )
    .to_owned()
}

pub fn duplicate(lang: Lang, path: &str) -> String {
    format!(
        "{path}: {}",
        lang.pick("sudah ada di daftar", "already in the list")
    )
}

pub fn not_a_folder(lang: Lang, path: &str) -> String {
    format!("{path}: {}", lang.pick("bukan folder", "not a folder"))
}

pub fn not_full_path(lang: Lang, path: &str) -> String {
    format!(
        "{path}: {}",
        lang.pick("bukan jalur lengkap", "not a full path")
    )
}

pub fn not_unicode(lang: Lang, path: &str) -> String {
    format!(
        "{path}: {}",
        lang.pick("nama bukan Unicode yang sah", "name is not valid Unicode")
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_text_has_both_languages() {
        for t in Text::ALL {
            for lang in [Lang::Id, Lang::En] {
                assert!(!t.get(lang).trim().is_empty(), "{t:?} {lang:?}");
                assert_eq!(Lang::from_code(lang.code()), Some(lang));
            }
        }
        for lang in [Lang::Id, Lang::En] {
            for s in [
                flight_of(lang, 1, 2),
                elapsed(lang, 3725),
                status(lang, Text::StateDone),
                file_missing(lang, "ys"),
                file_multiple(lang, "ys"),
                folder_unreadable(lang),
                duplicate(lang, "p"),
                not_a_folder(lang, "p"),
                not_full_path(lang, "p"),
                not_unicode(lang, "p"),
                process_again(lang, "p"),
                result_of(lang, "p"),
                remove_flight(lang, "p"),
                confirm_remove(lang, "p"),
                own_calibration_in_use(lang, "p"),
                own_colour_in_use(lang, "p"),
                project_folder(lang, "p"),
                own_colour(lang, "p"),
                runs_colour_flights(lang, 2),
                stopped_by(lang, "p"),
                issue(lang, Issue::Unreadable),
                problem(lang, Problem::NotTiff),
                problem(lang, Problem::NotOneCamera),
                problem(lang, Problem::NoPhotos),
                problem(lang, Problem::NoJpg),
                problem(lang, Problem::SharedPhotos),
                problem(lang, Problem::Above(0.0)),
                problem(lang, Problem::NoCameraCalib),
                result_kept(lang, "p"),
                not_deleted(lang, "p"),
                earlier_result(lang, "p"),
                flight_count(lang, 1),
                open_named(lang, "p"),
                remove_recent(lang).to_owned(),
                menu_of(lang, "p"),
                saved_projects(lang, 1),
                flight_count(lang, 0),
                changed(lang, UNIX_EPOCH),
                segment_counts(lang, 1, 2, 0),
                segment_name(lang, SegmentKind::Turn, None),
                segment_detail(lang, "p", 1.0, 2.0, 3),
                showing(lang, "p"),
                problem(lang, Problem::AllSix),
                problem(lang, Problem::Gcp(GcpError::BadColumns { line: 2 })),
                problem(lang, Problem::Range(0.0, 1.0)),
                flight_time(None),
                size(0),
                checked_flights(lang, 1),
                scan_capped(lang, 2),
                remove_data_folder(lang, "p"),
                calibration_of(lang, "p"),
                camera_number(lang, 0),
                calibration_error(lang, "p"),
                far_from_header(lang, 2000.0),
                baseline(lang, 40_000.0, true),
                coverage(lang, 0.4, true),
                antenna_header(lang, 1.0),
                antenna_differs(lang, 1.0),
                export_done(lang, "p", 1),
                export_failed(lang, "p", "q"),
                export_same(lang, "p"),
                export_cancelled(lang, "p"),
                sign_doubt(lang, Field::Lat, Problem::LatSign(true)),
                problem(lang, Problem::LatSign(true)),
                problem(lang, Problem::LonSign(false)),
                problem(lang, Problem::ManyBaseObs),
                problem(lang, Problem::ManySharedBaseObs),
                shared_base(lang, "f", "d"),
            ]
            .into_iter()
            .chain(Field::ALL.iter().map(|&f| field_label(lang, f).to_owned()))
            {
                assert!(!s.trim().is_empty());
            }
        }
        assert!(elapsed(Lang::En, 3725).ends_with("01:02:05"));
    }

    #[test]
    fn problem_messages_drop_the_label_hint() {
        assert_eq!(
            field_problem(Lang::En, Field::PhotoFolder, Problem::NoJpg),
            "Aerial photo folder: the folder holds no .jpg file"
        );
    }

    #[test]
    fn a_sign_problem_reads_as_one_sentence() {
        assert_eq!(
            field_problem(Lang::En, Field::Lat, Problem::LatSign(true)),
            "Base latitude should be negative (south) according to the RINEX header"
        );
    }

    #[test]
    fn card_dates_and_paths() {
        let at = |s| changed(Lang::En, UNIX_EPOCH + std::time::Duration::from_secs(s));
        assert_eq!(at(0), "Changed 1970-01-01 00:00 UTC");
        // leap day of a year divisible by 400, and the last minute of a year
        assert_eq!(at(951_825_599), "Changed 2000-02-29 11:59 UTC");
        assert_eq!(at(1_798_761_599), "Changed 2026-12-31 23:59 UTC");
        assert_eq!(at(1_798_761_600), "Changed 2027-01-01 00:00 UTC");
        assert_eq!(size(12_340_000), "12.3 MB");
        assert_eq!(size(7_000_000_000), "7.0 GB");
        assert_eq!(elide_middle("abcdef", 6), "abcdef");
        assert_eq!(elide_middle("abcdefgh", 5), "ab\u{2026}fgh");
        assert_eq!(elide_middle("éééé", 2), "é\u{2026}é");
        assert_eq!(elide_middle("abc", 0), "\u{2026}");
    }

    #[test]
    fn track_texts_and_info_rows() {
        assert_eq!(hms(3725.9), "01:02:05");
        assert_eq!(length_m(1240.0), "1.24 km");
        assert_eq!(length_m(850.4), "850 m");
        assert_eq!(track_name(rustation_geo::SegmentKind::Turn, 3), "T03");
        let report: Vec<String> = [
            "trajectory: sbg",
            "points_written: 10",
            "strip_before_rmse_dz_m: 0.080",
            "strip line 1: pairs 3 rmse_m 0.020",
            "strip_rmse_dz_m: 0.030",
            "crs: EPSG:32634",
        ]
        .map(str::to_owned)
        .into();
        for lang in [Lang::Id, Lang::En] {
            let rows = info_rows(lang, "f", "SBET a.sbet", None, &report, Some(5), Some(2));
            assert_eq!(rows[0].1, "f");
            let values: Vec<&str> = rows[1..].iter().map(|r| r.1.as_str()).collect();
            assert_eq!(
                values,
                [
                    "10",
                    "5",
                    "SBET a.sbet",
                    "0.080 \u{2192} 0.030 m",
                    "EPSG:32634",
                    "2"
                ]
            );
        }
    }

    #[test]
    fn counts_and_times_are_written_for_reading() {
        assert_eq!(grouped(Lang::Id, 5_000_000), "5.000.000");
        assert_eq!(grouped(Lang::En, 1234), "1,234");
        assert_eq!(grouped(Lang::En, 999), "999");
        assert_eq!(
            processed_lines(Lang::En, "f1", &["J05".into()], 16, false, false),
            "f1: Only lines with a changed range are processed: J05"
        );
        assert!(
            processed_lines(Lang::En, "f1", &[], 16, false, true).ends_with("\"Process again\".")
        );
        let said = |done| range_said(Lang::En, "J05", RangeChange::Saved(40.0), false, done);
        assert!(said(false).contains("will be processed"));
        assert!(said(true).ends_with("(needs \"Process again\")"));
        assert_eq!(
            range_said(Lang::En, "J05", RangeChange::BackPartly, false, true),
            "J05: range back as far as the neighbouring lines allow"
        );
    }

    #[test]
    fn segment_texts() {
        assert_eq!(
            segment_counts(Lang::Id, 14, 13, 2),
            "14 jalur, 13 belokan, 2 transit"
        );
        assert_eq!(
            segment_counts(Lang::En, 14, 13, 2),
            "14 survey lines, 13 turns, 2 transits"
        );
        assert_eq!(
            segment_counts(Lang::En, 1, 1, 1),
            "1 survey line, 1 turn, 1 transit"
        );
        let name = segment_name(Lang::En, SegmentKind::Survey, Some(3));
        assert_eq!(
            segment_detail(Lang::En, &name, 130.0, 45.4, 1),
            "Survey line 3, start 2:10, duration 0:45, 1 point"
        );
        assert_eq!(clock(4500.0), "75:00");
    }
}
