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

#[derive(serde::Serialize, Debug, PartialEq)]
pub struct OnlinePlace {
    pub label: String,
    pub lat: f64,
    pub lon: f64,
    /// "house", "road", "city"… as OpenStreetMap calls it.
    pub kind: String,
}

/// Search OpenStreetMap's Nominatim for an address. Sends `q` there; used only on request.
pub fn search_online(q: &str) -> Result<Vec<OnlinePlace>, String> {
    let q = q.trim();
    if q.is_empty() || q.len() > 300 {
        return Err("Type an address first".into());
    }
    let curl = crate::platform::which("curl").ok_or("curl is needed to search online")?;
    let ua = format!("Mnemosyne/{} (+{})", env!("CARGO_PKG_VERSION"), env!("CARGO_PKG_REPOSITORY"));
    let out = std::process::Command::new(curl)
        .args(["-s", "--max-time", "20", "-G", "-A", &ua, "--data-urlencode", &format!("q={q}")])
        .args(["--data-urlencode", "format=jsonv2", "--data-urlencode", "limit=6", "--data-urlencode", "accept-language=en"])
        .arg("https://nominatim.openstreetmap.org/search")
        .output()
        .map_err(|e| e.to_string())?;
    if out.stdout.is_empty() {
        return Err("Could not reach nominatim.openstreetmap.org".into());
    }
    parse_nominatim(&String::from_utf8_lossy(&out.stdout))
}

fn parse_nominatim(text: &str) -> Result<Vec<OnlinePlace>, String> {
    let j: serde_json::Value = serde_json::from_str(text).map_err(|_| "OpenStreetMap sent an answer Mnemosyne cannot read; try again in a minute".to_string())?;
    let arr = j.as_array().ok_or("OpenStreetMap sent no list")?;
    Ok(arr
        .iter()
        .filter_map(|r| {
            let lat = r["lat"].as_str()?.parse().ok()?;
            let lon = r["lon"].as_str()?.parse().ok()?;
            Some(OnlinePlace {
                label: r["display_name"].as_str().unwrap_or("").to_string(),
                lat,
                lon,
                kind: r["addresstype"].as_str().or(r["category"].as_str()).or(r["type"].as_str()).unwrap_or("").to_string(),
            })
        })
        .collect())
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
    fn reads_nominatim() {
        let t = r#"[{"lat":"40.9876","lon":"29.0283","display_name":"Moda Caddesi, Kadıköy, İstanbul, Türkiye","addresstype":"road"}]"#;
        let v = parse_nominatim(t).unwrap();
        assert_eq!(v[0].kind, "road");
        assert!((v[0].lat - 40.9876).abs() < 1e-9);
        assert!(parse_nominatim("<html>").is_err());
    }

    #[test]
    fn reads_gps() {
        let (lat, lon) = photo_gps(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/gps.jpg")).unwrap();
        assert!((lat - 41.0082).abs() < 1e-4 && (lon - 28.9784).abs() < 1e-4, "{lat} {lon}");
        assert!(photo_gps(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/nmap.xml")).is_none());
    }
}
