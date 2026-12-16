//! Sunrise and sunset, computed locally from latitude, longitude and time.
//!
//! Uses the standard low-precision solar position formulas ("sunrise
//! equation"). Accuracy is a minute or two, which is fine for a dashboard.

/// Hong Kong Observatory coordinates and UTC+8 (no daylight saving).
pub const HK_LAT: f64 = 22.302;
pub const HK_LON: f64 = 114.174;
pub const HK_UTC_OFFSET_SECS: i64 = 8 * 3600;

const J2000: f64 = 2451545.0;
const UNIX_EPOCH_JD: f64 = 2440587.5;
const SUNRISE_ALTITUDE_DEG: f64 = -0.833;

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct SunTimes {
    /// Local hour and minute, `[hour, minute]`.
    pub rise: [u8; 2],
    /// Local hour and minute, `[hour, minute]`.
    pub set: [u8; 2],
}

fn to_hour_minute(unix_secs: f64, tz_offset_secs: i64) -> [u8; 2] {
    let local_secs = unix_secs.round() as i64 + tz_offset_secs;
    let minutes_of_day = local_secs.div_euclid(60).rem_euclid(24 * 60);
    [(minutes_of_day / 60) as u8, (minutes_of_day % 60) as u8]
}

/// Compute local sunrise and sunset for the local calendar day of `now_unix`.
pub fn sun_times(now_unix: i64, lat: f64, lon: f64, tz_offset_secs: i64) -> SunTimes {
    let local = now_unix + tz_offset_secs;
    let local_day_start = local.div_euclid(86_400) * 86_400;
    // Solar noon is near 12:00 local mean time.
    let local_noon_unix = (local_day_start - tz_offset_secs + 43_200) as f64;
    let jd = local_noon_unix / 86_400.0 + UNIX_EPOCH_JD;

    let n = (jd - J2000 + 0.0008).ceil();
    let j_star = n - lon / 360.0;

    let m = (357.5291 + 0.985_600_28 * j_star)
        .rem_euclid(360.0)
        .to_radians();
    let c = 1.9148 * m.sin() + 0.02 * (2.0 * m).sin() + 0.0003 * (3.0 * m).sin();
    let lambda_deg = (m.to_degrees() + c + 180.0 + 102.9372).rem_euclid(360.0);
    let lambda = lambda_deg.to_radians();

    let j_transit = J2000 + j_star + 0.0053 * m.sin() - 0.0069 * (2.0 * lambda).sin();
    let sin_dec = lambda.sin() * 23.44_f64.to_radians().sin();
    let dec = sin_dec.asin();

    let lat_rad = lat.to_radians();
    let cos_w0 = (SUNRISE_ALTITUDE_DEG.to_radians().sin() - lat_rad.sin() * sin_dec)
        / (lat_rad.cos() * dec.cos());
    let cos_w0 = cos_w0.clamp(-1.0, 1.0);
    let w0_deg = cos_w0.acos().to_degrees();

    let j_rise = j_transit - w0_deg / 360.0;
    let j_set = j_transit + w0_deg / 360.0;

    let rise_unix = (j_rise - UNIX_EPOCH_JD) * 86_400.0;
    let set_unix = (j_set - UNIX_EPOCH_JD) * 86_400.0;

    SunTimes {
        rise: to_hour_minute(rise_unix, tz_offset_secs),
        set: to_hour_minute(set_unix, tz_offset_secs),
    }
}

/// Sunrise and sunset for Hong Kong on the local day of `now_unix`.
pub fn hk_sun_times(now_unix: i64) -> SunTimes {
    sun_times(now_unix, HK_LAT, HK_LON, HK_UTC_OFFSET_SECS)
}
