use chrono::{DateTime, Datelike, Duration, NaiveDate, TimeZone, Utc};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CurrencyRates {
    pub base: String,
    pub rates: HashMap<String, f64>,
}

impl Default for CurrencyRates {
    /// Offline baseline rates (USD-indexed) refreshed online when configured.
    fn default() -> Self {
        let mut rates = HashMap::new();
        for (code, rate) in [
            ("USD", 1.0),
            ("EUR", 0.92),
            ("GBP", 0.79),
            ("JPY", 152.0),
            ("INR", 84.5),
            ("CAD", 1.39),
            ("AUD", 1.53),
            ("CHF", 0.88),
            ("CNY", 7.22),
            ("KRW", 1390.0),
            ("SGD", 1.34),
            ("BRL", 5.75),
            ("MXN", 20.1),
            ("SEK", 10.6),
            ("NOK", 11.0),
            ("PLN", 4.02),
            ("TRY", 34.4),
            ("BTC", 1.0 / 95000.0),
            ("ETH", 1.0 / 3300.0),
            ("SOL", 1.0 / 180.0),
        ] {
            rates.insert(code.to_string(), rate);
        }
        Self {
            base: "USD".to_string(),
            rates,
        }
    }
}

impl CurrencyRates {
    pub fn convert(&self, amount: f64, from: &str, to: &str) -> Option<f64> {
        let from_up = from.to_ascii_uppercase();
        let to_up = to.to_ascii_uppercase();
        if from_up == "SATS" {
            let btc = amount / 100_000_000.0;
            return self.convert(btc, "BTC", &to_up);
        }
        if to_up == "SATS" {
            let btc = self.convert(amount, &from_up, "BTC")?;
            return Some(btc * 100_000_000.0);
        }
        let r_from = if from_up == self.base {
            1.0
        } else {
            *self.rates.get(&from_up)?
        };
        let r_to = if to_up == self.base {
            1.0
        } else {
            *self.rates.get(&to_up)?
        };
        if r_from <= 0.0 || !r_from.is_finite() || !r_to.is_finite() {
            return None;
        }
        Some((amount / r_from) * r_to)
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct CalcResult {
    pub expression: String,
    pub display: String,
    pub copy_text: String,
    pub source_badge: String,
    pub target_badge: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UnitCat {
    Length,
    Weight,
    Temperature,
    Time,
    Area,
    Volume,
    Speed,
    Pressure,
    DigitalStorage,
    DataRate,
    Energy,
    Power,
    Frequency,
    Angle,
}

#[derive(Debug, Clone)]
struct UnitDef {
    symbol: &'static str,
    name: &'static str,
    cat: UnitCat,
    factor: f64,
    offset: f64,
}

type UnitSpec = (&'static str, &'static str, UnitCat, f64, f64, &'static [&'static str]);

fn unit_table() -> HashMap<&'static str, UnitDef> {
    let mut m = HashMap::new();
    let entries: &[UnitSpec] = &[
        // Length (base: meter)
        ("mm", "Millimeters", UnitCat::Length, 0.001, 0.0, &["mm", "millimeter", "millimeters"]),
        ("cm", "Centimeters", UnitCat::Length, 0.01, 0.0, &["cm", "centimeter", "centimeters"]),
        ("m", "Meters", UnitCat::Length, 1.0, 0.0, &["m", "meter", "meters", "metre", "metres"]),
        ("km", "Kilometers", UnitCat::Length, 1000.0, 0.0, &["km", "kilometer", "kilometers"]),
        ("in", "Inches", UnitCat::Length, 0.0254, 0.0, &["in", "inch", "inches"]),
        ("ft", "Feet", UnitCat::Length, 0.3048, 0.0, &["ft", "foot", "feet"]),
        ("yd", "Yards", UnitCat::Length, 0.9144, 0.0, &["yd", "yard", "yards"]),
        ("mi", "Miles", UnitCat::Length, 1609.344, 0.0, &["mi", "mile", "miles"]),
        ("nmi", "Nautical Miles", UnitCat::Length, 1852.0, 0.0, &["nmi"]),
        // Weight (base: kilogram)
        ("mg", "Milligrams", UnitCat::Weight, 1e-6, 0.0, &["mg", "milligram", "milligrams"]),
        ("g", "Grams", UnitCat::Weight, 0.001, 0.0, &["g", "gram", "grams"]),
        ("kg", "Kilograms", UnitCat::Weight, 1.0, 0.0, &["kg", "kilogram", "kilograms", "kilo", "kilos"]),
        ("oz", "Ounces", UnitCat::Weight, 0.028349523125, 0.0, &["oz", "ounce", "ounces"]),
        ("lb", "Pounds", UnitCat::Weight, 0.45359237, 0.0, &["lb", "lbs", "pound", "pounds"]),
        ("t", "Tonnes", UnitCat::Weight, 1000.0, 0.0, &["t", "tonne", "tonnes"]),
        ("st", "Stone", UnitCat::Weight, 6.35029318, 0.0, &["st", "stone"]),
        // Temperature (base: Kelvin)
        ("°C", "Celsius", UnitCat::Temperature, 1.0, 273.15, &["c", "°c", "celsius", "centigrade"]),
        ("°F", "Fahrenheit", UnitCat::Temperature, 5.0 / 9.0, 255.3722222222222, &["f", "°f", "fahrenheit"]),
        ("K", "Kelvin", UnitCat::Temperature, 1.0, 0.0, &["k", "kelvin"]),
        // Time (base: second)
        ("ms", "Milliseconds", UnitCat::Time, 0.001, 0.0, &["ms", "millisecond", "milliseconds"]),
        ("s", "Seconds", UnitCat::Time, 1.0, 0.0, &["s", "sec", "secs", "second", "seconds"]),
        ("min", "Minutes", UnitCat::Time, 60.0, 0.0, &["min", "mins", "minute", "minutes"]),
        ("hr", "Hours", UnitCat::Time, 3600.0, 0.0, &["h", "hr", "hrs", "hour", "hours"]),
        ("day", "Days", UnitCat::Time, 86400.0, 0.0, &["d", "day", "days"]),
        ("week", "Weeks", UnitCat::Time, 604800.0, 0.0, &["wk", "week", "weeks"]),
        ("yr", "Years", UnitCat::Time, 31556952.0, 0.0, &["yr", "year", "years"]),
        // Area (base: m2)
        ("cm²", "Square Centimeters", UnitCat::Area, 0.0001, 0.0, &["cm2", "sqcm"]),
        ("m²", "Square Meters", UnitCat::Area, 1.0, 0.0, &["m2", "sqm"]),
        ("km²", "Square Kilometers", UnitCat::Area, 1e6, 0.0, &["km2", "sqkm"]),
        ("ft²", "Square Feet", UnitCat::Area, 0.09290304, 0.0, &["ft2", "sqft"]),
        ("acre", "Acres", UnitCat::Area, 4046.8564224, 0.0, &["acre", "acres"]),
        ("ha", "Hectares", UnitCat::Area, 10000.0, 0.0, &["ha", "hectare", "hectares"]),
        // Volume (base: m3)
        ("mL", "Milliliters", UnitCat::Volume, 1e-6, 0.0, &["ml", "milliliter", "milliliters"]),
        ("L", "Liters", UnitCat::Volume, 0.001, 0.0, &["l", "liter", "liters", "litre", "litres"]),
        ("gal", "Gallons", UnitCat::Volume, 0.003785411784, 0.0, &["gal", "gallon", "gallons"]),
        ("cup", "Cups", UnitCat::Volume, 0.0002365882365, 0.0, &["cup", "cups"]),
        ("fl oz", "Fluid Ounces", UnitCat::Volume, 2.95735295625e-5, 0.0, &["floz"]),
        // Speed (base: m/s)
        ("m/s", "Meters per Second", UnitCat::Speed, 1.0, 0.0, &["m/s", "mps"]),
        ("km/h", "Kilometers per Hour", UnitCat::Speed, 1.0 / 3.6, 0.0, &["km/h", "kmh", "kph"]),
        ("mph", "Miles per Hour", UnitCat::Speed, 0.44704, 0.0, &["mph"]),
        ("kn", "Knots", UnitCat::Speed, 0.5144444444444445, 0.0, &["kn", "knot", "knots"]),
        ("mach", "Mach", UnitCat::Speed, 340.29, 0.0, &["mach"]),
        // Pressure (base: Pa)
        ("Pa", "Pascals", UnitCat::Pressure, 1.0, 0.0, &["pa", "pascal", "pascals"]),
        ("kPa", "Kilopascals", UnitCat::Pressure, 1000.0, 0.0, &["kpa"]),
        ("bar", "Bar", UnitCat::Pressure, 100000.0, 0.0, &["bar", "bars"]),
        ("psi", "PSI", UnitCat::Pressure, 6894.757293168, 0.0, &["psi"]),
        ("atm", "Atmospheres", UnitCat::Pressure, 101325.0, 0.0, &["atm"]),
        // Digital Storage (base: byte)
        ("bit", "Bits", UnitCat::DigitalStorage, 0.125, 0.0, &["bit", "bits"]),
        ("B", "Bytes", UnitCat::DigitalStorage, 1.0, 0.0, &["b", "byte", "bytes"]),
        ("kB", "Kilobytes", UnitCat::DigitalStorage, 1000.0, 0.0, &["kb", "kilobyte", "kilobytes"]),
        ("MB", "Megabytes", UnitCat::DigitalStorage, 1e6, 0.0, &["mb", "megabyte", "megabytes"]),
        ("GB", "Gigabytes", UnitCat::DigitalStorage, 1e9, 0.0, &["gb", "gigabyte", "gigabytes"]),
        ("TB", "Terabytes", UnitCat::DigitalStorage, 1e12, 0.0, &["tb", "terabyte", "terabytes"]),
        ("KiB", "Kibibytes", UnitCat::DigitalStorage, 1024.0, 0.0, &["kib"]),
        ("MiB", "Mebibytes", UnitCat::DigitalStorage, 1048576.0, 0.0, &["mib"]),
        ("GiB", "Gibibytes", UnitCat::DigitalStorage, 1073741824.0, 0.0, &["gib"]),
        ("TiB", "Tebibytes", UnitCat::DigitalStorage, 1099511627776.0, 0.0, &["tib"]),
        // Data rate (base: B/s)
        ("bps", "Bits/s", UnitCat::DataRate, 0.125, 0.0, &["bps"]),
        ("Kbps", "Kilobits/s", UnitCat::DataRate, 125.0, 0.0, &["kbps"]),
        ("Mbps", "Megabits/s", UnitCat::DataRate, 125000.0, 0.0, &["mbps"]),
        ("Gbps", "Gigabits/s", UnitCat::DataRate, 125000000.0, 0.0, &["gbps"]),
        // Energy (base: J)
        ("J", "Joules", UnitCat::Energy, 1.0, 0.0, &["j", "joule", "joules"]),
        ("kJ", "Kilojoules", UnitCat::Energy, 1000.0, 0.0, &["kj"]),
        ("cal", "Calories", UnitCat::Energy, 4.184, 0.0, &["cal"]),
        ("kcal", "Kilocalories", UnitCat::Energy, 4184.0, 0.0, &["kcal"]),
        ("kWh", "Kilowatt Hours", UnitCat::Energy, 3600000.0, 0.0, &["kwh"]),
        // Power (base: W)
        ("W", "Watts", UnitCat::Power, 1.0, 0.0, &["w", "watt", "watts"]),
        ("kW", "Kilowatts", UnitCat::Power, 1000.0, 0.0, &["kw", "kilowatt", "kilowatts"]),
        ("hp", "Horsepower", UnitCat::Power, 745.6998715822702, 0.0, &["hp", "horsepower"]),
        // Frequency (base: Hz)
        ("Hz", "Hertz", UnitCat::Frequency, 1.0, 0.0, &["hz", "hertz"]),
        ("kHz", "Kilohertz", UnitCat::Frequency, 1e3, 0.0, &["khz"]),
        ("MHz", "Megahertz", UnitCat::Frequency, 1e6, 0.0, &["mhz"]),
        ("GHz", "Gigahertz", UnitCat::Frequency, 1e9, 0.0, &["ghz"]),
        // Angle (base: rad)
        ("rad", "Radians", UnitCat::Angle, 1.0, 0.0, &["rad", "radian", "radians"]),
        ("deg", "Degrees", UnitCat::Angle, std::f64::consts::PI / 180.0, 0.0, &["deg", "degree", "degrees", "°"]),
    ];

    for (symbol, name, cat, factor, offset, aliases) in entries {
        for &alias in *aliases {
            m.insert(
                alias,
                UnitDef {
                    symbol,
                    name,
                    cat: *cat,
                    factor: *factor,
                    offset: *offset,
                },
            );
        }
    }
    m
}

fn currency_aliases() -> HashMap<&'static str, &'static str> {
    let mut m = HashMap::new();
    for code in [
        "aed", "afn", "all", "amd", "aoa", "ars", "aud", "awg", "azn", "bam", "bbd", "bdt",
        "bhd", "bif", "bmd", "bnd", "bob", "brl", "bsd", "btn", "bwp", "byn", "bzd", "cad",
        "cdf", "chf", "clp", "cny", "cop", "crc", "cup", "cve", "czk", "djf", "dkk", "dop",
        "dzd", "egp", "ern", "etb", "eur", "fjd", "gbp", "gel", "ghs", "gmd", "gnf", "gtq",
        "gyd", "hkd", "hnl", "htg", "huf", "idr", "ils", "inr", "iqd", "irr", "isk", "jmd",
        "jod", "jpy", "kes", "kgs", "khr", "kmf", "krw", "kwd", "kzt", "lak", "lbp", "lkr",
        "lrd", "lsl", "lyd", "mad", "mdl", "mga", "mkd", "mmk", "mnt", "mop", "mru", "mur",
        "mvr", "mwk", "mxn", "myr", "mzn", "nad", "ngn", "nio", "nok", "npr", "nzd", "omr",
        "pab", "pen", "pgk", "php", "pkr", "pln", "pyg", "qar", "ron", "rsd", "rub", "rwf",
        "sar", "scr", "sdg", "sek", "sgd", "sle", "sos", "srd", "stn", "syp", "szl", "thb",
        "tjs", "tmt", "tnd", "top", "try", "ttd", "twd", "tzs", "uah", "ugx", "usd", "uyu",
        "uzs", "ves", "vnd", "vuv", "wst", "xaf", "xag", "xau", "xcd", "xof", "xpf", "yer",
        "zar", "zmw", "btc", "eth", "sol", "ada", "avax", "doge", "dot", "ltc", "pol", "usdt",
        "xrp", "xmr", "sats",
    ] {
        m.insert(code, code);
    }
    for (alias, code) in [
        ("$", "usd"),
        ("€", "eur"),
        ("£", "gbp"),
        ("¥", "jpy"),
        ("₹", "inr"),
        ("₩", "krw"),
        ("₽", "rub"),
        ("₺", "try"),
        ("₴", "uah"),
        ("฿", "thb"),
        ("₿", "btc"),
        ("dollar", "usd"),
        ("dollars", "usd"),
        ("euro", "eur"),
        ("euros", "eur"),
        ("pound", "gbp"),
        ("pounds", "gbp"),
        ("yen", "jpy"),
        ("yuan", "cny"),
        ("rmb", "cny"),
        ("rupee", "inr"),
        ("rupees", "inr"),
        ("bitcoin", "btc"),
        ("ether", "eth"),
        ("ethereum", "eth"),
        ("satoshi", "sats"),
        ("satoshis", "sats"),
    ] {
        m.insert(alias, code);
    }
    m
}

pub fn format_number(val: f64) -> String {
    if !val.is_finite() {
        return "Undefined".to_string();
    }
    if (val - val.round()).abs() < 1e-11 && val.abs() < 1e15 {
        return format!("{}", val.round() as i64);
    }
    let rounded = (val * 1e10).round() / 1e10;
    let s = format!("{rounded:.10}");
    let trimmed = s.trim_end_matches('0').trim_end_matches('.');
    if trimmed == "-0" {
        "0".to_string()
    } else {
        trimmed.to_string()
    }
}

pub fn evaluate(raw: &str, now: DateTime<Utc>, rates: &CurrencyRates) -> Option<CalcResult> {
    let trimmed = raw.trim().trim_end_matches('?').trim();
    if trimmed.is_empty() || trimmed.len() > 256 {
        return None;
    }

    if let Some(color) = eval_color(trimmed) {
        return Some(color);
    }
    if let Some(date) = eval_date_or_timestamp(trimmed, now) {
        return Some(date);
    }
    if let Some(base) = eval_radix_conversion(trimmed) {
        return Some(base);
    }
    if let Some(conv) = eval_unit_or_currency_conversion(trimmed, rates) {
        return Some(conv);
    }
    if let Some(pct) = eval_percentage_phrase(trimmed) {
        return Some(pct);
    }
    eval_math_expression(trimmed)
}

fn eval_color(trimmed: &str) -> Option<CalcResult> {
    if let Some(hex) = trimmed.strip_prefix('#') {
        if (hex.len() == 6 || hex.len() == 8) && hex.chars().all(|c| c.is_ascii_hexdigit()) {
            let r = u8::from_str_radix(&hex[0..2], 16).ok()?;
            let g = u8::from_str_radix(&hex[2..4], 16).ok()?;
            let b = u8::from_str_radix(&hex[4..6], 16).ok()?;
            let display = format!("rgb({r}, {g}, {b})");
            return Some(CalcResult {
                expression: trimmed.to_string(),
                display: display.clone(),
                copy_text: display,
                source_badge: "Hex Color".to_string(),
                target_badge: "RGB".to_string(),
            });
        }
    }
    None
}

fn eval_date_or_timestamp(trimmed: &str, now: DateTime<Utc>) -> Option<CalcResult> {
    let low = trimmed.to_ascii_lowercase();
    match low.as_str() {
        "now" | "today" => {
            let display = now.format("%Y-%m-%d %H:%M:%S UTC").to_string();
            return Some(CalcResult {
                expression: trimmed.to_string(),
                display: display.clone(),
                copy_text: display,
                source_badge: "Date".to_string(),
                target_badge: "UTC".to_string(),
            });
        }
        "tomorrow" => {
            let d = now + Duration::days(1);
            let display = d.format("%Y-%m-%d").to_string();
            return Some(CalcResult {
                expression: trimmed.to_string(),
                display: display.clone(),
                copy_text: display,
                source_badge: "Date".to_string(),
                target_badge: "Day".to_string(),
            });
        }
        "yesterday" => {
            let d = now - Duration::days(1);
            let display = d.format("%Y-%m-%d").to_string();
            return Some(CalcResult {
                expression: trimmed.to_string(),
                display: display.clone(),
                copy_text: display,
                source_badge: "Date".to_string(),
                target_badge: "Day".to_string(),
            });
        }
        "unix" | "timestamp" | "epoch" => {
            let ts = now.timestamp().to_string();
            return Some(CalcResult {
                expression: trimmed.to_string(),
                display: ts.clone(),
                copy_text: ts,
                source_badge: "Unix".to_string(),
                target_badge: "Seconds".to_string(),
            });
        }
        _ => {}
    }

    if let Some(rest) = low.strip_suffix(" to date").or_else(|| low.strip_suffix(" in date")) {
        if let Ok(ts) = rest.trim().parse::<i64>() {
            let dt = Utc.timestamp_opt(ts, 0).single()?;
            let display = dt.format("%Y-%m-%d %H:%M:%S UTC").to_string();
            return Some(CalcResult {
                expression: trimmed.to_string(),
                display: display.clone(),
                copy_text: display,
                source_badge: "Unix".to_string(),
                target_badge: "UTC".to_string(),
            });
        }
    }

    if let Some(target_str) = low.strip_prefix("days until ") {
        let target = NaiveDate::parse_from_str(target_str.trim(), "%Y-%m-%d").ok()?;
        let days = target.signed_duration_since(now.date_naive()).num_days();
        let display = format!("{days} days");
        return Some(CalcResult {
            expression: trimmed.to_string(),
            display,
            copy_text: days.to_string(),
            source_badge: "Date".to_string(),
            target_badge: "Days".to_string(),
        });
    }

    for op in [" + ", " - "] {
        if let Some((lhs, rhs)) = low.split_once(op) {
            let base = match lhs.trim() {
                "today" | "now" => now.date_naive(),
                other => NaiveDate::parse_from_str(other, "%Y-%m-%d").ok()?,
            };
            let sign = if op.contains('+') { 1i64 } else { -1i64 };
            let parts: Vec<&str> = rhs.split_whitespace().collect();
            if parts.len() == 2 {
                let n: i64 = parts[0].parse().ok()?;
                let days = match parts[1] {
                    "d" | "day" | "days" => n * sign,
                    "wk" | "week" | "weeks" => n * 7 * sign,
                    _ => return None,
                };
                let target = base + Duration::days(days);
                let display = format!("{} ({})", target.format("%Y-%m-%d"), target.weekday());
                return Some(CalcResult {
                    expression: trimmed.to_string(),
                    display,
                    copy_text: target.format("%Y-%m-%d").to_string(),
                    source_badge: "Date".to_string(),
                    target_badge: "Result".to_string(),
                });
            }
        }
    }
    None
}

fn eval_radix_conversion(trimmed: &str) -> Option<CalcResult> {
    let low = trimmed.to_ascii_lowercase();
    for sep in [" to ", " in ", " -> "] {
        if let Some((lhs, rhs)) = low.split_once(sep) {
            let val = parse_int_any_radix(lhs.trim())?;
            let (display, target_badge) = match rhs.trim() {
                "hex" | "hexadecimal" => (format!("0x{val:X}"), "Hexadecimal"),
                "bin" | "binary" => (format!("0b{val:b}"), "Binary"),
                "oct" | "octal" => (format!("0o{val:o}"), "Octal"),
                "dec" | "decimal" => (val.to_string(), "Decimal"),
                _ => return None,
            };
            return Some(CalcResult {
                expression: trimmed.to_string(),
                display: display.clone(),
                copy_text: display,
                source_badge: "Base".to_string(),
                target_badge: target_badge.to_string(),
            });
        }
    }

    if low.starts_with("0x") || low.starts_with("0b") || low.starts_with("0o") {
        let val = parse_int_any_radix(&low)?;
        let display = val.to_string();
        return Some(CalcResult {
            expression: trimmed.to_string(),
            display: display.clone(),
            copy_text: display,
            source_badge: if low.starts_with("0x") {
                "Hexadecimal"
            } else if low.starts_with("0b") {
                "Binary"
            } else {
                "Octal"
            }
            .to_string(),
            target_badge: "Decimal".to_string(),
        });
    }
    None
}

fn parse_int_any_radix(s: &str) -> Option<i64> {
    let clean = s.replace('_', "");
    if let Some(hex) = clean.strip_prefix("0x") {
        i64::from_str_radix(hex, 16).ok()
    } else if let Some(bin) = clean.strip_prefix("0b") {
        i64::from_str_radix(bin, 2).ok()
    } else if let Some(oct) = clean.strip_prefix("0o") {
        i64::from_str_radix(oct, 8).ok()
    } else {
        clean.parse::<i64>().ok()
    }
}

fn eval_unit_or_currency_conversion(trimmed: &str, rates: &CurrencyRates) -> Option<CalcResult> {
    let low = trimmed.to_ascii_lowercase();
    let (lhs, rhs) = [" to ", " in ", " -> ", " as "]
        .iter()
        .find_map(|sep| low.split_once(sep))?;

    let lhs = lhs.trim();
    let rhs = rhs.trim();
    let (amount, from_token) = split_amount_and_unit(lhs)?;
    let to_token = rhs;

    let units = unit_table();
    if let (Some(u_from), Some(u_to)) = (units.get(from_token), units.get(to_token)) {
        if u_from.cat != u_to.cat {
            return None;
        }
        let base_val = amount * u_from.factor + u_from.offset;
        let out_val = (base_val - u_to.offset) / u_to.factor;
        let formatted = format_number(out_val);
        let display = format!("{formatted} {}", u_to.symbol);
        return Some(CalcResult {
            expression: format!("{} {}", format_number(amount), u_from.symbol),
            display: display.clone(),
            copy_text: display,
            source_badge: u_from.name.to_string(),
            target_badge: u_to.name.to_string(),
        });
    }

    let currencies = currency_aliases();
    if let (Some(&c_from), Some(&c_to)) = (currencies.get(from_token), currencies.get(to_token)) {
        let out = rates.convert(amount, c_from, c_to)?;
        let rounded = if c_to == "btc" || c_to == "eth" {
            format_number((out * 1e6).round() / 1e6)
        } else if c_to == "sats" {
            format_number(out.round())
        } else {
            format!("{out:.2}")
        };
        let display = format!("{rounded} {}", c_to.to_ascii_uppercase());
        return Some(CalcResult {
            expression: format!("{} {}", format_number(amount), c_from.to_ascii_uppercase()),
            display: display.clone(),
            copy_text: display,
            source_badge: c_from.to_ascii_uppercase(),
            target_badge: c_to.to_ascii_uppercase(),
        });
    }
    None
}

fn split_amount_and_unit(lhs: &str) -> Option<(f64, &str)> {
    // Prefix currency signs like "$100" or "€50"
    for sign in ["$", "€", "£", "¥", "₹", "₩", "₽", "₺", "₴", "฿", "₿"] {
        if let Some(rest) = lhs.strip_prefix(sign) {
            let amt = eval_pure_scalar(rest.trim())?;
            return Some((amt, sign));
        }
    }
    if let Some((num_part, unit_part)) = lhs.rsplit_once(char::is_whitespace) {
        let amt = eval_pure_scalar(num_part.trim())?;
        return Some((amt, unit_part.trim()));
    }
    let split_idx = lhs
        .char_indices()
        .find(|&(_, ch)| !(ch.is_ascii_digit() || ch == '.' || ch == '-' || ch == '+'))
        .map(|(i, _)| i)?;
    if split_idx == 0 {
        return None;
    }
    let amt = lhs[..split_idx].parse::<f64>().ok()?;
    Some((amt, lhs[split_idx..].trim()))
}

fn eval_percentage_phrase(trimmed: &str) -> Option<CalcResult> {
    let low = trimmed.to_ascii_lowercase();
    if let Some((pct_part, total_part)) = low.split_once("% of ") {
        let p = eval_pure_scalar(pct_part.trim())?;
        let total = eval_pure_scalar(total_part.trim())?;
        let out = (p / 100.0) * total;
        let display = format_number(out);
        return Some(CalcResult {
            expression: trimmed.to_string(),
            display: display.clone(),
            copy_text: display,
            source_badge: "Percentage".to_string(),
            target_badge: "Result".to_string(),
        });
    }
    if let Some(rest) = low.strip_suffix('%') {
        for op in ['+', '-'] {
            if let Some((base_s, pct_s)) = rest.rsplit_once(op) {
                let base = eval_pure_scalar(base_s.trim())?;
                let pct = eval_pure_scalar(pct_s.trim())?;
                let out = if op == '+' {
                    base * (1.0 + pct / 100.0)
                } else {
                    base * (1.0 - pct / 100.0)
                };
                let display = format_number(out);
                return Some(CalcResult {
                    expression: trimmed.to_string(),
                    display: display.clone(),
                    copy_text: display,
                    source_badge: "Percentage".to_string(),
                    target_badge: "Result".to_string(),
                });
            }
        }
    }
    None
}

fn eval_math_expression(trimmed: &str) -> Option<CalcResult> {
    // Require at least one operator, function call, or non-trivial expression so lone numbers
    // stay normal app/clipboard queries unless radix-prefixed.
    let has_op = trimmed.chars().any(|c| {
        matches!(
            c,
            '+' | '-' | '*' | '/' | '^' | '%' | '(' | ')' | '×' | '÷' | '!'
        )
    });
    if !has_op {
        return None;
    }
    let val = eval_pure_scalar(trimmed)?;
    if !val.is_finite() {
        return None;
    }
    let display = format_number(val);
    Some(CalcResult {
        expression: trimmed.to_string(),
        display: display.clone(),
        copy_text: display,
        source_badge: "Expression".to_string(),
        target_badge: "Result".to_string(),
    })
}

#[derive(Debug, Clone, PartialEq)]
enum Tok {
    Num(f64),
    Ident(String),
    Op(char),
    Comma,
    LParen,
    RParen,
}

fn tokenize_math(expr: &str) -> Option<Vec<Tok>> {
    let normalized = expr
        .replace('×', "*")
        .replace('÷', "/")
        .replace('−', "-")
        .replace(',', "");
    let bytes = normalized.as_bytes();
    let mut toks = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        let b = bytes[i];
        if b.is_ascii_whitespace() {
            i += 1;
            continue;
        }
        if b.is_ascii_digit() || b == b'.' {
            let start = i;
            while i < bytes.len()
                && (bytes[i].is_ascii_digit() || bytes[i] == b'.' || bytes[i] == b'_')
            {
                i += 1;
            }
            if i < bytes.len() && (bytes[i] == b'e' || bytes[i] == b'E') {
                i += 1;
                if i < bytes.len() && (bytes[i] == b'+' || bytes[i] == b'-') {
                    i += 1;
                }
                while i < bytes.len() && bytes[i].is_ascii_digit() {
                    i += 1;
                }
            }
            let num: f64 = normalized[start..i].replace('_', "").parse().ok()?;
            toks.push(Tok::Num(num));
            continue;
        }
        if b.is_ascii_alphabetic() {
            let start = i;
            while i < bytes.len() && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_') {
                i += 1;
            }
            toks.push(Tok::Ident(normalized[start..i].to_ascii_lowercase()));
            continue;
        }
        match b {
            b'(' => toks.push(Tok::LParen),
            b')' => toks.push(Tok::RParen),
            b',' => toks.push(Tok::Comma),
            b'+' | b'-' | b'*' | b'/' | b'^' | b'%' | b'!' => toks.push(Tok::Op(b as char)),
            _ => return None,
        }
        i += 1;
    }
    Some(toks)
}

pub fn eval_pure_scalar(expr: &str) -> Option<f64> {
    let toks = tokenize_math(expr)?;
    if toks.is_empty() {
        return None;
    }
    let mut p = Parser { toks: &toks, pos: 0 };
    let v = p.parse_expr()?;
    if p.pos == p.toks.len() {
        Some(v)
    } else {
        None
    }
}

struct Parser<'a> {
    toks: &'a [Tok],
    pos: usize,
}

impl<'a> Parser<'a> {
    fn peek(&self) -> Option<&Tok> {
        self.toks.get(self.pos)
    }

    fn next(&mut self) -> Option<Tok> {
        let tok = self.toks.get(self.pos)?.clone();
        self.pos += 1;
        Some(tok)
    }

    fn parse_expr(&mut self) -> Option<f64> {
        let mut lhs = self.parse_term()?;
        while let Some(Tok::Op(op @ ('+' | '-'))) = self.peek().cloned() {
            self.pos += 1;
            let rhs = self.parse_term()?;
            lhs = if op == '+' { lhs + rhs } else { lhs - rhs };
        }
        Some(lhs)
    }

    fn parse_term(&mut self) -> Option<f64> {
        let mut lhs = self.parse_power()?;
        loop {
            match self.peek() {
                Some(Tok::Op(op @ ('*' | '/' | '%'))) => {
                    let op = *op;
                    self.pos += 1;
                    let rhs = self.parse_power()?;
                    lhs = match op {
                        '*' => lhs * rhs,
                        '/' => {
                            if rhs == 0.0 {
                                return None;
                            }
                            lhs / rhs
                        }
                        '%' => lhs % rhs,
                        _ => unreachable!(),
                    };
                }
                // Implicit multiplication: `2pi`, `2(3+4)`
                Some(Tok::LParen) | Some(Tok::Ident(_)) => {
                    let rhs = self.parse_power()?;
                    lhs *= rhs;
                }
                _ => break,
            }
        }
        Some(lhs)
    }

    fn parse_power(&mut self) -> Option<f64> {
        let base = self.parse_unary()?;
        if let Some(Tok::Op('^')) = self.peek() {
            self.pos += 1;
            let exp = self.parse_power()?;
            return Some(base.powf(exp));
        }
        Some(base)
    }

    fn parse_unary(&mut self) -> Option<f64> {
        match self.peek() {
            Some(Tok::Op('+')) => {
                self.pos += 1;
                self.parse_unary()
            }
            Some(Tok::Op('-')) => {
                self.pos += 1;
                Some(-self.parse_unary()?)
            }
            _ => self.parse_postfix(),
        }
    }

    fn parse_postfix(&mut self) -> Option<f64> {
        let mut val = self.parse_primary()?;
        while let Some(Tok::Op('!')) = self.peek() {
            self.pos += 1;
            if val < 0.0 || val > 170.0 || (val - val.round()).abs() > 1e-9 {
                return None;
            }
            let n = val.round() as u64;
            val = (1..=n).fold(1.0_f64, |acc, k| acc * (k as f64));
        }
        Some(val)
    }

    fn parse_primary(&mut self) -> Option<f64> {
        match self.next()? {
            Tok::Num(n) => Some(n),
            Tok::LParen => {
                let v = self.parse_expr()?;
                match self.next()? {
                    Tok::RParen => Some(v),
                    _ => None,
                }
            }
            Tok::Ident(name) => {
                if let Some(Tok::LParen) = self.peek() {
                    self.pos += 1;
                    let arg1 = self.parse_expr()?;
                    let arg2 = if let Some(Tok::Comma) = self.peek() {
                        self.pos += 1;
                        Some(self.parse_expr()?)
                    } else {
                        None
                    };
                    match self.next()? {
                        Tok::RParen => {}
                        _ => return None,
                    }
                    eval_func(&name, arg1, arg2)
                } else {
                    match name.as_str() {
                        "pi" => Some(std::f64::consts::PI),
                        "e" => Some(std::f64::consts::E),
                        "tau" => Some(std::f64::consts::TAU),
                        "phi" => Some((1.0 + 5.0_f64.sqrt()) * 0.5),
                        _ => None,
                    }
                }
            }
            _ => None,
        }
    }
}

fn eval_func(name: &str, a: f64, b: Option<f64>) -> Option<f64> {
    match (name, b) {
        ("sqrt", None) => Some(a.sqrt()),
        ("cbrt", None) => Some(a.cbrt()),
        ("abs", None) => Some(a.abs()),
        ("floor", None) => Some(a.floor()),
        ("ceil", None) => Some(a.ceil()),
        ("round", None) => Some(a.round()),
        ("sin", None) => Some(a.sin()),
        ("cos", None) => Some(a.cos()),
        ("tan", None) => Some(a.tan()),
        ("asin", None) => Some(a.asin()),
        ("acos", None) => Some(a.acos()),
        ("atan", None) => Some(a.atan()),
        ("ln", None) => Some(a.ln()),
        ("log" | "log10", None) => Some(a.log10()),
        ("log2", None) => Some(a.log2()),
        ("exp", None) => Some(a.exp()),
        ("pow", Some(exp)) => Some(a.powf(exp)),
        ("min", Some(other)) => Some(a.min(other)),
        ("max", Some(other)) => Some(a.max(other)),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn evaluates_arithmetic_and_percentages() {
        let now = Utc.with_ymd_and_hms(2026, 12, 24, 12, 0, 0).unwrap();
        let rates = CurrencyRates::default();
        assert_eq!(evaluate("2 + 3 * 4", now, &rates).unwrap().display, "14");
        assert_eq!(evaluate("sqrt(144) + 5!", now, &rates).unwrap().display, "132");
        assert_eq!(evaluate("20% of 150", now, &rates).unwrap().display, "30");
        assert_eq!(evaluate("200 + 15%", now, &rates).unwrap().display, "230");
    }

    #[test]
    fn evaluates_units_currencies_bases_and_dates() {
        let now = Utc.with_ymd_and_hms(2026, 12, 24, 12, 0, 0).unwrap();
        let rates = CurrencyRates::default();
        assert_eq!(evaluate("100 c to f", now, &rates).unwrap().display, "212 °F");
        assert_eq!(evaluate("5 km in m", now, &rates).unwrap().display, "5000 m");
        assert_eq!(evaluate("255 to hex", now, &rates).unwrap().display, "0xFF");
        assert_eq!(evaluate("0xff to bin", now, &rates).unwrap().display, "0b11111111");
        assert_eq!(evaluate("100 usd to eur", now, &rates).unwrap().display, "92.00 EUR");
        assert_eq!(evaluate("today + 7 days", now, &rates).unwrap().copy_text, "2026-12-31");
        assert_eq!(evaluate("#ff8000", now, &rates).unwrap().display, "rgb(255, 128, 0)");
    }
}
