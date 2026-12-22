//! Every user-visible string, in both languages (ADR-013).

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
    RtklibFolder => ("Folder alat RTKLIB (opsional)", "RTKLIB tools folder (optional)"),
    NewProject => ("Proyek baru", "New project"),
    ProjectName => ("Nama proyek", "Project name"),
    ProjectFolder => ("Folder proyek (jalur lengkap)", "Project folder (full path)"),
    Create => ("Buat proyek", "Create project"),
    OpenProject => ("Buka proyek", "Open project"),
    FolderToOpen => ("Folder proyek yang dibuka", "Project folder to open"),
    Open => ("Buka", "Open"),
    Recent => ("Proyek terakhir", "Recent projects"),
    NoRecent => ("Belum ada proyek.", "No projects yet."),
    CloseProject => ("Tutup proyek", "Close project"),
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
    NoFlights => ("Belum ada penerbangan.", "No flights yet."),
    ProcessAll => ("Proses semua", "Process all"),
    Remove => ("Hapus dari daftar", "Remove from list"),
    Result => ("Hasil", "Result"),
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
    View3d => ("Tampilan 3D", "3D view"),
    ViewTop => ("Tampak atas", "Top view"),
    ViewPerspective => ("Perspektif", "Perspective"),
    ViewFit => ("Paskan", "Fit"),
    ColorHeight => ("Tinggi", "Height"),
    ColorIntensity => ("Intensitas", "Intensity"),
    ColorLine => ("Jalur terbang", "Flight line"),
    ColorReturn => ("Nomor return", "Return number"),
    ColorRgb => ("RGB", "RGB"),
    PointTwoPx => ("2 px", "2 px"),
    PointOnePx => ("1 px", "1 px"),
    PointsShown => ("Titik tampil / total", "Points shown / total"),
    ViewerEmpty => ("Belum ada point cloud.", "No point cloud yet."),
    ViewerNoPoints => ("Berkas tidak berisi titik.", "The file has no points."),
    ViewerLoading => ("Memuat point cloud", "Loading point cloud"),
    ViewerError => ("Point cloud tidak bisa dibuka", "Cannot open the point cloud"),
    ViewerStopped => ("Pemuatan berhenti tak terduga.", "Loading stopped unexpectedly."),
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
            ] {
                assert!(!s.trim().is_empty());
            }
        }
        assert!(elapsed(Lang::En, 3725).ends_with("01:02:05"));
    }
}
