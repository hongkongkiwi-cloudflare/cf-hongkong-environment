//! Canonical weather model. Every data source and every output format
//! (Bonjourr today, others later) talks to this type, not to HKO JSON.

use serde::{Deserialize, Serialize};

/// One cached snapshot of Hong Kong weather, in one language.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Snapshot {
    /// Unix time (seconds) when the snapshot was fetched from HKO.
    pub fetched_at: i64,
    /// HKO language code: `en`, `tc` or `sc`.
    pub lang: String,
    pub current: Current,
    pub forecast: Vec<DayForecast>,
    pub local_forecast: Option<LocalForecast>,
    /// Active weather warnings, as listed by HKO `warnsum`.
    #[serde(default)]
    pub warnings: Vec<Warning>,
    /// Special Weather Tips, as listed by HKO `swt`.
    #[serde(default)]
    pub special_tips: Vec<SpecialTip>,
}

/// One active warning from the HKO `warnsum` feed.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Warning {
    /// Warning family key from `warnsum`, for example `WRAIN` or `WTCSGNL`.
    pub family: String,
    /// Specific signal code, for example `WRAINR` or `TC8NE`.
    pub code: String,
    /// Warning name, in the snapshot language.
    pub name: String,
    /// Signal detail such as `Red` or `Strong Wind Signal No. 3`.
    #[serde(rename = "type", default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<String>,
    /// `ISSUE`, `REISSUE`, `EXTEND`, `UPDATE` or `CANCEL`.
    pub action_code: String,
    #[serde(default)]
    pub issue_time: String,
    #[serde(default)]
    pub update_time: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expire_time: Option<String>,
}

/// One Special Weather Tip from HKO `swt`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct SpecialTip {
    pub desc: String,
    #[serde(default)]
    pub update_time: String,
}

/// Current conditions from the HKO `rhrread` feed.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Current {
    /// Air temperature at the Hong Kong Observatory, Celsius.
    pub temp_c: f64,
    /// Relative humidity at the Hong Kong Observatory, percent.
    pub humidity: Option<f64>,
    /// HKO weather icon code (50-93).
    pub icon: u32,
    /// Short caption for the icon, in the snapshot language.
    pub description: String,
    /// HKO observation time (ISO 8601 string, as sent by HKO).
    pub updated_at: String,
    /// Highest district rainfall in the last hour, millimetres.
    pub rainfall_max_mm: Option<f64>,
}

/// One day of the HKO nine-day forecast (`fnd`).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct DayForecast {
    /// Forecast date, `YYYYMMDD`.
    pub date: String,
    /// Weekday name, in the snapshot language.
    pub weekday: String,
    /// HKO weather icon code (50-93).
    pub icon: u32,
    /// Short caption for the icon, in the snapshot language.
    pub description: String,
    /// HKO forecast text.
    pub weather: String,
    /// Probability of significant rain (`Low`, `Medium Low`, `Medium`, `Medium High`, `High`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub psr: Option<String>,
    /// Forecast wind text.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wind: Option<String>,
    pub max_c: f64,
    pub min_c: f64,
}

/// Local weather forecast text (`flw`).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct LocalForecast {
    pub period: String,
    pub description: String,
    pub outlook: String,
    pub updated_at: String,
}

/// HKO language codes we accept.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Lang {
    #[default]
    En,
    Tc,
    Sc,
}

impl Lang {
    /// Parse a user-supplied language. Returns `None` for unknown values.
    pub fn parse(value: &str) -> Option<Lang> {
        match value.trim().to_ascii_lowercase().as_str() {
            "en" | "en-gb" | "en-us" => Some(Lang::En),
            "tc" | "zh-hk" | "zh-hant" | "zh-tw" => Some(Lang::Tc),
            "sc" | "zh-cn" | "zh-hans" | "zh" => Some(Lang::Sc),
            _ => None,
        }
    }

    pub fn hko(self) -> &'static str {
        match self {
            Lang::En => "en",
            Lang::Tc => "tc",
            Lang::Sc => "sc",
        }
    }

    /// Language tag reported in Bonjourr `meta.lang`.
    pub fn tag(self) -> &'static str {
        match self {
            Lang::En => "en",
            Lang::Tc => "zh-hk",
            Lang::Sc => "zh-cn",
        }
    }
}

/// HKO weather icon code → short caption in English, Traditional Chinese,
/// Simplified Chinese. Source: https://www.hko.gov.hk/en/textonly/explain/wxicon.htm
pub fn icon_caption(code: u32, lang: Lang) -> &'static str {
    let (en, tc, sc) = match code {
        50 => ("Sunny", "陽光充沛", "阳光充沛"),
        51 => ("Sunny Periods", "間有陽光", "间有阳光"),
        52 => ("Sunny Intervals", "短暫陽光", "短暂阳光"),
        53 => (
            "Sunny Periods with A Few Showers",
            "間有陽光幾陣驟雨",
            "间有阳光几阵骤雨",
        ),
        54 => (
            "Sunny Intervals with Showers",
            "短暫陽光有驟雨",
            "短暂阳光有骤雨",
        ),
        60 => ("Cloudy", "多雲", "多云"),
        61 => ("Overcast", "密雲", "密云"),
        62 => ("Light Rain", "微雨", "微雨"),
        63 => ("Rain", "雨", "雨"),
        64 => ("Heavy Rain", "大雨", "大雨"),
        65 => ("Thunderstorms", "雷暴", "雷暴"),
        70..=75 => ("Fine", "天色良好", "天色良好"),
        76 => ("Mainly Cloudy", "大致多雲", "大致多云"),
        77 => ("Mainly Fine", "天色大致良好", "天色大致良好"),
        80 => ("Windy", "大風", "大风"),
        81 => ("Dry", "乾燥", "干燥"),
        82 => ("Humid", "潮濕", "潮湿"),
        83 => ("Fog", "霧", "雾"),
        84 => ("Mist", "薄霧", "薄雾"),
        85 => ("Haze", "煙霞", "烟霞"),
        90 => ("Hot", "熱", "热"),
        91 => ("Warm", "暖", "暖"),
        92 => ("Cool", "涼", "凉"),
        93 => ("Cold", "冷", "冷"),
        _ => ("Cloudy", "多雲", "多云"),
    };
    match lang {
        Lang::En => en,
        Lang::Tc => tc,
        Lang::Sc => sc,
    }
}
