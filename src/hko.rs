//! HKO open data feeds → canonical [`Snapshot`].
//!
//! Feeds used (all keyless, no auth):
//! - `rhrread`: current readings (temperature, humidity, icon, rainfall)
//! - `fnd`: nine-day forecast
//! - `flw`: local weather forecast text

use serde::Deserialize;
use serde_json::Value;

use crate::model::{
    icon_caption, Current, DayForecast, Lang, LocalForecast, Snapshot, SpecialTip, Warning,
};

/// HKO weather API endpoint. `data_type` is `rhrread`, `fnd` or `flw`.
pub fn feed_url(data_type: &str, lang: Lang) -> String {
    format!(
        "https://data.weather.gov.hk/weatherAPI/opendata/weather.php?dataType={data_type}&lang={}",
        lang.hko()
    )
}

#[derive(Debug, Deserialize)]
struct Reading {
    #[serde(default)]
    place: String,
    value: Option<f64>,
}

#[derive(Debug, Deserialize)]
struct ReadingBlock {
    #[serde(default)]
    data: Vec<Reading>,
}

#[derive(Debug, Deserialize)]
struct RainEntry {
    max: Option<f64>,
    #[serde(rename = "main", default)]
    maintenance: String,
}

#[derive(Debug, Deserialize)]
struct RainBlock {
    #[serde(default)]
    data: Vec<RainEntry>,
}

#[derive(Debug, Deserialize)]
struct Rhrread {
    temperature: Option<ReadingBlock>,
    humidity: Option<ReadingBlock>,
    rainfall: Option<RainBlock>,
    #[serde(default)]
    icon: Vec<u32>,
    #[serde(rename = "updateTime", default)]
    update_time: String,
}

#[derive(Debug, Deserialize)]
struct TempValue {
    value: f64,
}

#[derive(Debug, Deserialize)]
struct FndDay {
    #[serde(rename = "forecastDate")]
    forecast_date: String,
    #[serde(default)]
    week: String,
    #[serde(default, rename = "forecastWeather")]
    forecast_weather: String,
    #[serde(rename = "forecastMaxtemp")]
    forecast_max_temp: Option<TempValue>,
    #[serde(rename = "forecastMintemp")]
    forecast_min_temp: Option<TempValue>,
    #[serde(rename = "ForecastIcon")]
    forecast_icon: u32,
    #[serde(rename = "PSR", default)]
    psr: Option<String>,
    #[serde(rename = "forecastWind", default)]
    forecast_wind: Option<String>,
}

#[derive(Debug, Deserialize)]
struct WarnsumEntry {
    #[serde(default)]
    name: String,
    #[serde(default)]
    code: String,
    #[serde(rename = "type", default)]
    kind: Option<String>,
    #[serde(rename = "actionCode", default)]
    action_code: String,
    #[serde(rename = "issueTime", default)]
    issue_time: String,
    #[serde(rename = "updateTime", default)]
    update_time: String,
    #[serde(rename = "expireTime", default)]
    expire_time: Option<String>,
}

#[derive(Debug, Deserialize)]
struct SwtEntry {
    #[serde(default)]
    desc: String,
    #[serde(rename = "updateTime", default)]
    update_time: String,
}

#[derive(Debug, Deserialize)]
struct Fnd {
    #[serde(rename = "weatherForecast")]
    weather_forecast: Vec<FndDay>,
}

#[derive(Debug, Deserialize)]
struct Flw {
    #[serde(rename = "forecastPeriod", default)]
    forecast_period: String,
    #[serde(rename = "forecastDesc", default)]
    forecast_desc: String,
    #[serde(default)]
    outlook: String,
    #[serde(rename = "updateTime", default)]
    update_time: String,
}

fn observatory_value(block: Option<&ReadingBlock>) -> Option<f64> {
    let block = block?;
    let station = block
        .data
        .iter()
        .find(|r| r.place.contains("Observatory") || r.place.contains("天文台"))
        .or_else(|| block.data.first());
    station.and_then(|r| r.value)
}

/// Parse the `rhrread` feed.
pub fn parse_current(value: &Value, lang: Lang) -> Result<Current, String> {
    let feed: Rhrread = serde_json::from_value(value.clone())
        .map_err(|e| format!("invalid rhrread payload: {e}"))?;

    let temp_c =
        observatory_value(feed.temperature.as_ref()).ok_or("rhrread has no temperature reading")?;
    let humidity = observatory_value(feed.humidity.as_ref());
    let icon = feed.icon.first().copied().unwrap_or(60);
    let rainfall_max_mm = feed.rainfall.as_ref().and_then(|r| {
        r.data
            .iter()
            .filter(|entry| !entry.maintenance.eq_ignore_ascii_case("TRUE"))
            .filter_map(|entry| entry.max)
            .fold(None, |acc: Option<f64>, v| {
                Some(acc.map_or(v, |a| a.max(v)))
            })
    });

    Ok(Current {
        temp_c,
        humidity,
        icon,
        description: icon_caption(icon, lang).to_string(),
        updated_at: feed.update_time,
        rainfall_max_mm,
    })
}

/// Parse the `fnd` nine-day forecast feed.
pub fn parse_forecast(value: &Value, lang: Lang) -> Result<Vec<DayForecast>, String> {
    let feed: Fnd =
        serde_json::from_value(value.clone()).map_err(|e| format!("invalid fnd payload: {e}"))?;

    if feed.weather_forecast.is_empty() {
        return Err("fnd returned no forecast days".to_string());
    }

    let mut days = Vec::with_capacity(feed.weather_forecast.len());
    for day in feed.weather_forecast {
        let (Some(max), Some(min)) = (day.forecast_max_temp, day.forecast_min_temp) else {
            continue;
        };
        let non_empty = |v: Option<String>| v.filter(|s| !s.trim().is_empty());
        days.push(DayForecast {
            date: day.forecast_date,
            weekday: day.week,
            icon: day.forecast_icon,
            description: icon_caption(day.forecast_icon, lang).to_string(),
            weather: day.forecast_weather,
            psr: non_empty(day.psr),
            wind: non_empty(day.forecast_wind),
            max_c: max.value,
            min_c: min.value,
        });
    }

    if days.is_empty() {
        return Err("fnd has no forecast day with temperatures".to_string());
    }
    Ok(days)
}

/// Parse the `flw` local forecast feed.
pub fn parse_local_forecast(value: &Value) -> Option<LocalForecast> {
    let feed: Flw = serde_json::from_value(value.clone()).ok()?;
    if feed.forecast_desc.is_empty() && feed.outlook.is_empty() {
        return None;
    }
    Some(LocalForecast {
        period: feed.forecast_period,
        description: feed.forecast_desc,
        outlook: feed.outlook,
        updated_at: feed.update_time,
    })
}

/// Parse the `warnsum` feed. `CANCEL` statements are dropped because the
/// warning is no longer in force.
pub fn parse_warnings(value: &Value) -> Vec<Warning> {
    let Some(map) = value.as_object() else {
        return Vec::new();
    };
    let mut warnings: Vec<Warning> = map
        .iter()
        .filter_map(|(family, entry)| {
            let entry: WarnsumEntry = serde_json::from_value(entry.clone()).ok()?;
            if entry.action_code.eq_ignore_ascii_case("CANCEL") {
                return None;
            }
            if entry.name.is_empty() && entry.code.is_empty() {
                return None;
            }
            Some(Warning {
                family: family.clone(),
                code: entry.code,
                name: entry.name,
                kind: entry.kind.filter(|t| !t.trim().is_empty()),
                action_code: entry.action_code,
                issue_time: entry.issue_time,
                update_time: entry.update_time,
                expire_time: entry.expire_time,
            })
        })
        .collect();
    warnings.sort_by(|a, b| a.family.cmp(&b.family));
    warnings
}

/// Parse the `swt` feed into Special Weather Tips.
pub fn parse_special_tips(value: &Value) -> Vec<SpecialTip> {
    let entries: Vec<SwtEntry> = value
        .get("swt")
        .and_then(|v| serde_json::from_value(v.clone()).ok())
        .unwrap_or_default();
    entries
        .into_iter()
        .filter(|tip| !tip.desc.trim().is_empty())
        .map(|tip| SpecialTip {
            desc: tip.desc,
            update_time: tip.update_time,
        })
        .collect()
}

/// Build a snapshot from the HKO feed payloads. `warnsum`, `swt` and `flw`
/// are optional: a missing feed does not fail the snapshot.
pub fn build_snapshot(
    fetched_at: i64,
    lang: Lang,
    rhrread: &Value,
    fnd: &Value,
    flw: Option<&Value>,
    warnsum: Option<&Value>,
    swt: Option<&Value>,
) -> Result<Snapshot, String> {
    Ok(Snapshot {
        fetched_at,
        lang: lang.hko().to_string(),
        current: parse_current(rhrread, lang)?,
        forecast: parse_forecast(fnd, lang)?,
        local_forecast: flw.and_then(parse_local_forecast),
        warnings: warnsum.map(parse_warnings).unwrap_or_default(),
        special_tips: swt.map(parse_special_tips).unwrap_or_default(),
    })
}
