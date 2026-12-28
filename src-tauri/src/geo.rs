//! Where a photo was taken, from the GPS tags in its EXIF data.

use std::collections::HashMap;
use std::sync::Mutex;

/// (latitude, longitude) in degrees, or None if the file has no usable GPS tags.
pub fn photo_gps(path: &str) -> Option<(f64, f64)> {
    let file = std::fs::File::open(path).ok()?;
    let exif = exif::Reader::new().read_from_container(&mut std::io::BufReader::new(file)).ok()?;
    let deg = |tag, rtag, neg: &str| -> Option<f64> {
        let f = exif.get_field(tag, exif::In::PRIMARY)?;
        let v = match &f.value {
            exif::Value::Rational(r) if !r.is_empty() => {
                let p = |i: usize| r.get(i).map(|x| x.to_f64()).unwrap_or(0.0);
                p(0) + p(1) / 60.0 + p(2) / 3600.0
            }
            _ => return None,
        };
        let r = exif.get_field(rtag, exif::In::PRIMARY).map(|f| f.display_value().to_string()).unwrap_or_default();
        Some(if r.trim().eq_ignore_ascii_case(neg) { -v } else { v })
    };
    let lat = deg(exif::Tag::GPSLatitude, exif::Tag::GPSLatitudeRef, "S")?;
    let lon = deg(exif::Tag::GPSLongitude, exif::Tag::GPSLongitudeRef, "W")?;
    let ok = lat.is_finite() && lon.is_finite() && lat.abs() <= 90.0 && lon.abs() <= 180.0 && !(lat == 0.0 && lon == 0.0);
    ok.then_some((lat, lon))
}

static CACHE: Mutex<Option<HashMap<String, Option<(f64, f64)>>>> = Mutex::new(None);

/// `photo_gps`, remembered by file hash: photos never change once saved.
pub fn photo_gps_cached(sha: &str, path: &str) -> Option<(f64, f64)> {
    if let Some(v) = CACHE.lock().ok().and_then(|c| c.as_ref().and_then(|m| m.get(sha).copied())) {
        return v;
    }
    let v = photo_gps(path);
    if let Ok(mut c) = CACHE.lock() {
        c.get_or_insert_with(HashMap::new).insert(sha.to_string(), v);
    }
    v
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_gps() {
        let (lat, lon) = photo_gps(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/gps.jpg")).unwrap();
        assert!((lat - 41.0082).abs() < 1e-4 && (lon - 28.9784).abs() < 1e-4, "{lat} {lon}");
        assert!(photo_gps(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/nmap.xml")).is_none());
    }
}
