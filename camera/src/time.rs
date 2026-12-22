//! Photo time = EVENT_C time + latency.

use rustation_time::GpsTime;

use crate::CameraError;

/// Photo latency after its EVENT_C, seconds, for the Qube 640 embedded camera. Measured on two
/// flights (0.23 to 0.26 s depending on flight and score, `docs/research/kamera.md`).
pub const DEFAULT_PHOTO_LATENCY_S: f64 = 0.25;

/// GPST of each photo: photo `i` belongs to event `i + 1` (the first event has no photo; measured
/// on both sample flights as a count, `events == photos + 1`), shifted by `latency_s` seconds
/// (positive = the photo is taken after the event). Events must strictly increase.
pub fn photo_times(
    events_gpst: &[GpsTime],
    photo_count: usize,
    latency_s: f64,
) -> Result<Vec<GpsTime>, CameraError> {
    if Some(events_gpst.len()) != photo_count.checked_add(1) {
        return Err(CameraError::CountMismatch {
            photos: photo_count,
            events: events_gpst.len(),
        });
    }
    if !latency_s.is_finite() {
        return Err(CameraError::BadLatency);
    }
    if let Some(i) = events_gpst
        .windows(2)
        .position(|w| matches!(w, [a, b] if b <= a))
    {
        return Err(CameraError::NonIncreasingEvents { index: i + 1 });
    }
    // `as` saturates for absurd latencies
    let shift = (latency_s * 1e9).round() as i64;
    Ok(events_gpst
        .iter()
        .skip(1)
        .map(|t| GpsTime::from_ns(t.as_ns().saturating_add(shift)))
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(s: &[i64]) -> Vec<GpsTime> {
        s.iter()
            .map(|s| GpsTime::from_ns(s * 1_000_000_000))
            .collect()
    }

    #[test]
    fn photo_i_takes_event_i_plus_one() {
        let t = photo_times(&at(&[10, 12, 14]), 2, 0.25).unwrap();
        assert_eq!(
            t.iter().map(|t| t.as_ns()).collect::<Vec<_>>(),
            [12_250_000_000, 14_250_000_000]
        );
        let t = photo_times(&at(&[10, 12]), 1, -0.5).unwrap();
        assert_eq!(t[0].as_ns(), 11_500_000_000);
    }

    #[test]
    fn rejects_counts_order_and_latency() {
        assert_eq!(
            photo_times(&at(&[1, 2]), 2, 0.0),
            Err(CameraError::CountMismatch {
                photos: 2,
                events: 2
            })
        );
        assert_eq!(
            photo_times(&at(&[1, 2, 3, 4]), 2, 0.0),
            Err(CameraError::CountMismatch {
                photos: 2,
                events: 4
            })
        );
        assert!(photo_times(&[], usize::MAX, 0.0).is_err());
        assert_eq!(
            photo_times(&at(&[1, 3, 3]), 2, 0.0),
            Err(CameraError::NonIncreasingEvents { index: 2 })
        );
        assert_eq!(
            photo_times(&at(&[1, 2]), 1, f64::NAN),
            Err(CameraError::BadLatency)
        );
    }
}
