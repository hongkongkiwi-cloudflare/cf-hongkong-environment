//! Canonical snapshot → Bonjourr weather API "simple" format.
//!
//! Format reference: https://github.com/victrme/bonjourr-apis/blob/main/docs/WEATHER.md

use serde::{Deserialize, Serialize};

use crate::model::{Lang, Snapshot, Warning};
use crate::sun::{hk_sun_times, HK_LAT, HK_LON};

/// Temperature unit requested by the caller.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Unit {
    Celsius,
    Fahrenheit,
}

impl Unit {
    pub fn parse(value: Option<&str>) -> Unit {
        match value.map(|v| v.trim().to_ascii_uppercase()).as_deref() {
            Some("F") => Unit::Fahrenheit,
            _ => Unit::Celsius,
        }
    }

    fn convert(self, celsius: f64) -> f64 {
        match self {
            Unit::Celsius => celsius,
            Unit::Fahrenheit => celsius * 9.0 / 5.0 + 32.0,
        }
    }
}

/// Bonjourr "simple" weather response.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct BonjourrWeather {
    pub meta: Meta,
    pub geo: Geo,
    pub now: Now,
    pub sun: Sun,
    pub daily: Vec<Daily>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Meta {
    pub url: String,
    pub lang: String,
    pub provider: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Geo {
    pub lat: f64,
    pub lon: f64,
    pub city: String,
    pub country: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Now {
    pub icon: String,
    pub temp: i64,
    pub feels: i64,
    pub description: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Sun {
    pub rise: [u8; 2],
    pub set: [u8; 2],
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Daily {
    pub time: String,
    pub high: i64,
    pub low: i64,
}

/// HKO icon code → Bonjourr simple icon name.
///
/// Union: clearsky | fewclouds | brokenclouds | overcastclouds | sunnyrain |
/// lightrain | rain | thunderstorm | snow | mist.
///
/// Bonjourr picks day or night itself from its own sunrise/sunset, and its
/// sprite has no night `sunnyrain`. So HKO 53/54 (sun with showers) map to
/// `lightrain`, which has both day and night sprites.
pub fn icon_name(hko_icon: u32) -> &'static str {
    match hko_icon {
        50 | 70..=75 | 90..=93 => "clearsky",
        51 | 52 | 77 | 81 => "fewclouds",
        53 | 54 => "lightrain",
        60 | 76 | 80 => "brokenclouds",
        61 => "overcastclouds",
        62 => "lightrain",
        63 | 64 => "rain",
        65 => "thunderstorm",
        82..=85 => "mist",
        _ => "fewclouds",
    }
}

/// Sort order for active warnings in the short description. Lower is sooner.
/// Cyclone signals come first, then rainstorm, thunderstorm, flooding, landslip,
/// monsoon, fire, temperature warnings and finally tsunami.
fn warning_priority(family: &str) -> u8 {
    match family {
        "WTCSGNL" => 0,
        "WRAIN" => 1,
        "WTS" => 2,
        "WFNTSA" => 3,
        "WL" => 4,
        "WMSGNL" => 5,
        "WFIRE" => 6,
        "WHOT" => 7,
        "WCOLD" => 8,
        "WFROST" => 9,
        "WTMW" => 10,
        _ => 11,
    }
}

/// Short warning phrase, for example `Red Rainstorm Warning Signal` or
/// `Strong Wind Signal No. 3`.
fn warning_phrase(warning: &Warning, lang: Lang) -> String {
    let kind = warning.kind.as_deref().map(str::trim).unwrap_or("");
    let name = warning.name.trim();
    let code = warning.code.trim();

    match warning.family.as_str() {
        // `type` is the colour, `name` is the signal name.
        "WRAIN" | "WFIRE" if !kind.is_empty() && !name.is_empty() => match lang {
            Lang::En => format!("{kind} {name}"),
            Lang::Tc | Lang::Sc => format!("{kind}{name}"),
        },
        _ if !kind.is_empty() => kind.to_string(),
        _ if !name.is_empty() => name.to_string(),
        _ => code.to_string(),
    }
}

/// Description shown by Bonjourr. It is the current HKO caption, plus any
/// active warnings in force. Bonjourr adds the full stop itself.
pub fn description(snapshot: &Snapshot, lang: Lang) -> String {
    let caption = snapshot.current.description.trim().to_string();
    let mut warnings: Vec<&Warning> = snapshot
        .warnings
        .iter()
        .filter(|w| !w.action_code.eq_ignore_ascii_case("CANCEL"))
        .collect();
    if warnings.is_empty() {
        return caption;
    }
    warnings.sort_by_key(|w| warning_priority(&w.family));

    let phrases: Vec<String> = warnings
        .iter()
        .map(|w| warning_phrase(w, lang))
        .filter(|p| !p.is_empty())
        .collect();
    if phrases.is_empty() {
        return caption;
    }

    match lang {
        Lang::En => format!("{caption}. {} in force", phrases.join(", ")),
        Lang::Tc | Lang::Sc => format!("{caption}，{}生效", phrases.join("、")),
    }
}

/// Apparent temperature in Celsius. Uses the Australian BOM formula when it
/// is hot and humid; otherwise returns the air temperature (HKO gives no wind).
fn feels_like_c(temp_c: f64, humidity: Option<f64>) -> f64 {
    let Some(rh) = humidity else {
        return temp_c;
    };
    if temp_c < 27.0 {
        return temp_c;
    }
    let vapour_pressure = (rh / 100.0) * 6.105 * (17.27 * temp_c / (237.7 + temp_c)).exp();
    temp_c + 0.33 * vapour_pressure - 4.0
}

/// `YYYYMMDD` → `YYYY-MM-DDT04:00:00.000Z` (noon Hong Kong time).
fn forecast_time(date: &str) -> Option<String> {
    if date.len() != 8 || !date.chars().all(|c| c.is_ascii_digit()) {
        return None;
    }
    let (year, rest) = date.split_at(4);
    let (month, day) = rest.split_at(2);
    let month: u32 = month.parse().ok()?;
    let day: u32 = day.parse().ok()?;
    if !(1..=12).contains(&month) || !(1..=31).contains(&day) {
        return None;
    }
    Some(format!("{year}-{month:02}-{day:02}T04:00:00.000Z"))
}

fn city(lang: Lang) -> &'static str {
    match lang {
        Lang::En => "Hong Kong",
        Lang::Tc | Lang::Sc => "香港",
    }
}

/// HKO home page in the response language, used for the weather link.
fn source_url(lang: Lang) -> &'static str {
    match lang {
        Lang::En => "https://www.hko.gov.hk/en/index.html",
        Lang::Tc => "https://www.hko.gov.hk/tc/index.html",
        Lang::Sc => "https://www.hko.gov.hk/sc/index.html",
    }
}

/// Convert a canonical snapshot into the Bonjourr simple weather response.
pub fn to_bonjourr(snapshot: &Snapshot, lang: Lang, unit: Unit) -> BonjourrWeather {
    let temp_c = snapshot.current.temp_c;
    let feels_c = feels_like_c(temp_c, snapshot.current.humidity);
    let now_unix = snapshot.fetched_at;
    let sun = hk_sun_times(now_unix);

    let daily = snapshot
        .forecast
        .iter()
        .take(5)
        .filter_map(|day| {
            Some(Daily {
                time: forecast_time(&day.date)?,
                high: unit.convert(day.max_c).round() as i64,
                low: unit.convert(day.min_c).round() as i64,
            })
        })
        .collect();

    BonjourrWeather {
        meta: Meta {
            url: source_url(lang).to_string(),
            lang: lang.tag().to_string(),
            provider: "hko".to_string(),
        },
        geo: Geo {
            lat: HK_LAT,
            lon: HK_LON,
            city: city(lang).to_string(),
            country: "HK".to_string(),
        },
        now: Now {
            icon: icon_name(snapshot.current.icon).to_string(),
            temp: unit.convert(temp_c).round() as i64,
            feels: unit.convert(feels_c).round() as i64,
            description: description(snapshot, lang),
        },
        sun: Sun {
            rise: sun.rise,
            set: sun.set,
        },
        daily,
    }
}
