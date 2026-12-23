//! `<stem>.ties`: the temporary work file that carries one flight from step to step of a strip
//! adjustment over several flights (`process --ties`, `adjust`, `adjust-report`). Little-endian
//! binary. It holds positions: never print it, and errors say nothing of its content.

use std::path::Path;

use rustation_geo::{CellHeight, Gcp, TieMean, TiePoint, Ties};

use crate::info::fail;
use crate::{CliError, lines_file};

const MAGIC: &[u8; 8] = b"RSTNTIES";
const VERSION: u32 = 2;
const END: &[u8; 8] = b"RSTNEND\0";

/// Positions, so no `Debug`.
#[derive(Clone, Default)]
pub struct TiesFile {
    pub epsg: u32,
    /// Digest of the lidar calibration and overrides texts: equal means one boresight.
    pub calibration: u64,
    /// Digest of the GCP list.
    pub gcp: u64,
    /// Digest of the scan angle limit and the time windows.
    pub cut: u64,
    /// Digest of the file itself, set by `read`.
    pub digest: u64,
    /// The `inputs` entry of the adjust file.
    pub inputs: String,
    /// The inputs in words, for the report's summary.
    pub run: Vec<(String, String)>,
    /// Strips of the processed window.
    pub strips: Vec<u16>,
    pub ties: Ties,
    pub cells: Vec<CellHeight>,
    /// Per GCP: (line, dz).
    pub gcp_dz: Vec<Vec<(u16, f64)>>,
}

impl TiesFile {
    /// Whether two runs had the same inputs, zone, calibration, GCP list, cut and strips.
    pub fn same_run(&self, o: &TiesFile) -> bool {
        (self.epsg, self.calibration, self.gcp, self.cut) == (o.epsg, o.calibration, o.gcp, o.cut)
            && self.inputs == o.inputs
            && self.strips == o.strips
    }
}

pub fn gcp_digest(gcps: &[Gcp]) -> u64 {
    lines_file::fnv(
        gcps.iter()
            .flat_map(|g| [g.easting_m, g.northing_m, g.h_m])
            .flat_map(f64::to_le_bytes),
    )
}

fn count(out: &mut Vec<u8>, n: usize) {
    // a count above u32 would need a file above 4 GB; the reader then rejects it
    out.extend(u32::try_from(n).unwrap_or(u32::MAX).to_le_bytes());
}

fn text(out: &mut Vec<u8>, s: &str) {
    count(out, s.len());
    out.extend(s.bytes());
}

fn floats(out: &mut Vec<u8>, v: &[f64]) {
    out.extend(v.iter().flat_map(|x| x.to_le_bytes()));
}

fn encode(f: &TiesFile) -> Vec<u8> {
    let mut o = MAGIC.to_vec();
    o.extend(VERSION.to_le_bytes());
    o.extend(f.epsg.to_le_bytes());
    o.extend(f.calibration.to_le_bytes());
    o.extend(f.gcp.to_le_bytes());
    o.extend(f.cut.to_le_bytes());
    text(&mut o, &f.inputs);
    count(&mut o, f.run.len());
    for (k, v) in &f.run {
        text(&mut o, k);
        text(&mut o, v);
    }
    count(&mut o, f.strips.len());
    o.extend(f.strips.iter().flat_map(|s| s.to_le_bytes()));
    count(&mut o, f.ties.means.len());
    for m in &f.ties.means {
        o.extend(m.cell.0.to_le_bytes());
        o.extend(m.cell.1.to_le_bytes());
        o.extend(m.line.to_le_bytes());
        floats(&mut o, &[m.z, m.j[0], m.j[1], m.j[2], m.tau]);
    }
    count(&mut o, f.ties.durations.len());
    for &(line, s) in &f.ties.durations {
        o.extend(line.to_le_bytes());
        floats(&mut o, &[s]);
    }
    count(&mut o, f.ties.gcp.len());
    for points in &f.ties.gcp {
        count(&mut o, points.len());
        for (line, p) in points {
            o.extend(line.to_le_bytes());
            floats(&mut o, &[p.tau, p.z_m, p.j[0], p.j[1], p.j[2]]);
        }
    }
    count(&mut o, f.cells.len());
    for c in &f.cells {
        o.extend(c.ix.to_le_bytes());
        o.extend(c.iy.to_le_bytes());
        o.extend(c.line.to_le_bytes());
        floats(&mut o, &[c.mean_m]);
    }
    count(&mut o, f.gcp_dz.len());
    for points in &f.gcp_dz {
        count(&mut o, points.len());
        for &(line, dz) in points {
            o.extend(line.to_le_bytes());
            floats(&mut o, &[dz]);
        }
    }
    o.extend(END);
    o
}

/// What is left of the file; `None` when it ends too early.
struct Bytes<'a>(&'a [u8]);

impl Bytes<'_> {
    fn take<const N: usize>(&mut self) -> Option<[u8; N]> {
        let (head, rest) = self.0.split_first_chunk::<N>()?;
        self.0 = rest;
        Some(*head)
    }

    fn u16(&mut self) -> Option<u16> {
        self.take().map(u16::from_le_bytes)
    }

    fn u32(&mut self) -> Option<u32> {
        self.take().map(u32::from_le_bytes)
    }

    fn u64(&mut self) -> Option<u64> {
        self.take().map(u64::from_le_bytes)
    }

    fn i64(&mut self) -> Option<i64> {
        self.take().map(i64::from_le_bytes)
    }

    fn f64(&mut self) -> Option<f64> {
        self.take().map(f64::from_le_bytes)
    }

    fn floats<const N: usize>(&mut self) -> Option<[f64; N]> {
        let mut v = [0.0; N];
        for x in &mut v {
            *x = self.f64()?;
        }
        Some(v)
    }

    /// A counted list whose items take at least `size` bytes: a count that cannot fit in the rest
    /// of the file is refused before anything is allocated.
    fn list<T>(
        &mut self,
        size: usize,
        mut item: impl FnMut(&mut Self) -> Option<T>,
    ) -> Option<Vec<T>> {
        let n = usize::try_from(self.u32()?).ok()?;
        if n.checked_mul(size)? > self.0.len() {
            return None;
        }
        let mut v = Vec::with_capacity(n);
        for _ in 0..n {
            v.push(item(self)?);
        }
        Some(v)
    }

    fn text(&mut self) -> Option<String> {
        String::from_utf8(self.list(1, |b| b.take::<1>().map(|x| x[0]))?).ok()
    }
}

fn decode(data: &[u8]) -> Option<TiesFile> {
    let mut b = Bytes(data);
    if &b.take::<8>()? != MAGIC || b.u32()? != VERSION {
        return None;
    }
    let f = TiesFile {
        epsg: b.u32()?,
        calibration: b.u64()?,
        gcp: b.u64()?,
        cut: b.u64()?,
        digest: 0,
        inputs: b.text()?,
        run: b.list(8, |b| Some((b.text()?, b.text()?)))?,
        strips: b.list(2, Bytes::u16)?,
        ties: Ties {
            means: b.list(58, |b| {
                let cell = (b.i64()?, b.i64()?);
                let line = b.u16()?;
                let [z, j0, j1, j2, tau] = b.floats()?;
                Some(TieMean {
                    cell,
                    line,
                    z,
                    j: [j0, j1, j2],
                    tau,
                })
            })?,
            durations: b.list(10, |b| Some((b.u16()?, b.f64()?)))?,
            gcp: b.list(4, |b| {
                b.list(42, |b| {
                    let line = b.u16()?;
                    let [tau, z_m, j0, j1, j2] = b.floats()?;
                    let j = [j0, j1, j2];
                    Some((line, TiePoint { tau, z_m, j }))
                })
            })?,
        },
        cells: b.list(26, |b| {
            Some(CellHeight {
                ix: b.i64()?,
                iy: b.i64()?,
                line: b.u16()?,
                mean_m: b.f64()?,
            })
        })?,
        gcp_dz: b.list(4, |b| b.list(10, |b| Some((b.u16()?, b.f64()?))))?,
    };
    (&b.take::<8>()? == END && b.0.is_empty()).then_some(f)
}

// shortcut: the file is built and read in memory, like the cells it holds; stream it when flights
// outgrow that.
pub fn write(path: &Path, f: &TiesFile) -> Result<(), CliError> {
    std::fs::write(path, encode(f)).map_err(|e| fail(format!("cannot write the ties file: {e}")))
}

pub fn read(path: &Path) -> Result<TiesFile, CliError> {
    let data = std::fs::read(path).map_err(|e| fail(format!("cannot read a ties file: {e}")))?;
    let mut file =
        decode(&data).ok_or_else(|| fail("a ties file is cut, damaged or of another version"))?;
    file.digest = lines_file::fnv(data);
    Ok(file)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> TiesFile {
        let j = [1.5, -2.5, 0.25];
        TiesFile {
            epsg: 32748,
            calibration: 7,
            gcp: 9,
            cut: 11,
            digest: 0,
            inputs: "sbg flight none".into(),
            run: vec![("trajectory".into(), "sbg".into())],
            strips: vec![1, 2],
            ties: Ties {
                means: vec![TieMean {
                    cell: (-4, 8),
                    line: 1,
                    z: 50.25,
                    j,
                    tau: -0.5,
                }],
                gcp: vec![
                    vec![(
                        2,
                        TiePoint {
                            tau: 0.1,
                            z_m: 0.2,
                            j,
                        },
                    )],
                    Vec::new(),
                ],
                durations: vec![(1, 61.5), (2, 20.0)],
            },
            cells: vec![CellHeight {
                ix: -1,
                iy: 3,
                line: 2,
                mean_m: 12.125,
            }],
            gcp_dz: vec![Vec::new(), vec![(1, -0.03)]],
        }
    }

    #[test]
    fn round_trip_is_exact() {
        let bytes = encode(&sample());
        let back = decode(&bytes).expect("decode");
        assert!(back.same_run(&sample()));
        assert_eq!(encode(&back), bytes);
        assert_eq!((back.ties.means.len(), back.cells.len()), (1, 1));
        assert_eq!(back.gcp_dz[1].len(), 1);
        assert_eq!(back.ties.durations, [(1, 61.5), (2, 20.0)]);
    }

    #[test]
    fn cut_and_damaged_files_are_errors() {
        let bytes = encode(&sample());
        for n in 0..bytes.len() {
            assert!(decode(&bytes[..n]).is_none(), "{n}");
        }
        assert!(decode(&[&bytes[..], &[0]].concat()).is_none(), "trailing");
        let mut old = bytes.clone();
        old[8] = 1;
        assert!(decode(&old).is_none(), "version 1");
        for at in [0, 8] {
            let mut bad = bytes.clone();
            bad[at] ^= 1;
            assert!(decode(&bad).is_none(), "{at}");
        }
        // any four bytes read as a huge count must not allocate or panic
        for at in 0..bytes.len() - 4 {
            let mut bad = bytes.clone();
            bad[at..at + 4].copy_from_slice(&u32::MAX.to_le_bytes());
            let _ = decode(&bad);
        }
    }
}
