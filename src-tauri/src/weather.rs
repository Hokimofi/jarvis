//! Previsão do tempo pelo Open-Meteo (gratuito, sem chave, uso não comercial). Só o nome da cidade
//! que o usuário configurou sai do PC.

use crate::audio::resolve::fold;
use serde_json::Value;
use std::time::Duration;

#[derive(Debug, Clone, PartialEq)]
pub struct Day {
    pub code: i64,
    pub min: f64,
    pub max: f64,
    pub rain_pct: i64,
}

/// Códigos WMO usados pelo Open-Meteo.
pub fn sky(code: i64) -> &'static str {
    match code {
        0 => "céu limpo",
        1 | 2 => "poucas nuvens",
        3 => "nublado",
        45 | 48 => "neblina",
        51..=57 => "garoa",
        61..=67 | 80..=82 => "chuva",
        71..=77 | 85 | 86 => "neve",
        95..=99 => "temporal",
        _ => "tempo variável",
    }
}

/// "como está o tempo", "vai chover amanhã?" → `true` para amanhã.
pub fn asks(text: &str) -> Option<bool> {
    let t = fold(text);
    let t = t.strip_prefix("ei jarvis ").or_else(|| t.strip_prefix("jarvis ")).unwrap_or(&t);
    let starts = ["como esta o tempo", "como ta o tempo", "como vai ficar o tempo", "vai chover", "qual a previsao", "previsao do tempo", "qual a temperatura"];
    (t.split_whitespace().count() <= 9 && starts.iter().any(|p| t.starts_with(p))).then(|| t.contains("amanha"))
}

pub fn parse_place(body: &str) -> Option<(f64, f64, String)> {
    let v: Value = serde_json::from_str(body).ok()?;
    let r = v["results"].get(0)?;
    Some((r["latitude"].as_f64()?, r["longitude"].as_f64()?, r["name"].as_str()?.to_string()))
}

pub fn parse_days(body: &str) -> Option<Vec<Day>> {
    let v: Value = serde_json::from_str(body).ok()?;
    let d = &v["daily"];
    (0..d["weather_code"].as_array()?.len())
        .map(|i| {
            Some(Day {
                code: d["weather_code"][i].as_i64()?,
                max: d["temperature_2m_max"][i].as_f64()?,
                min: d["temperature_2m_min"][i].as_f64()?,
                rain_pct: d["precipitation_probability_max"][i].as_i64().unwrap_or(0),
            })
        })
        .collect()
}

pub fn describe(city: &str, day: &Day, tomorrow: bool) -> String {
    format!(
        "{} em {city}: {}, entre {:.0} e {:.0} graus, {}% de chance de chuva.",
        if tomorrow { "Amanhã" } else { "Hoje" },
        sky(day.code),
        day.min,
        day.max,
        day.rain_pct
    )
}

fn encode(s: &str) -> String {
    s.bytes().map(|b| if b.is_ascii_alphanumeric() || b == b'-' { (b as char).to_string() } else { format!("%{b:02X}") }).collect()
}

fn get(url: &str) -> Result<String, String> {
    ureq::get(url)
        .config()
        .timeout_global(Some(Duration::from_secs(12)))
        .build()
        .call()
        .and_then(|r| r.into_body().read_to_string())
        .map_err(|_| "Não consegui consultar a previsão agora (sem internet?).".to_string())
}

pub fn forecast(city: &str, tomorrow: bool) -> Result<String, String> {
    let city = city.trim();
    if city.is_empty() {
        return Err("Diga a sua cidade em Configurações > Geral para eu ver a previsão.".into());
    }
    let place = get(&format!("https://geocoding-api.open-meteo.com/v1/search?count=1&language=pt&name={}", encode(city)))?;
    let (lat, lon, name) = parse_place(&place).ok_or("Não achei essa cidade.")?;
    let body = get(&format!(
        "https://api.open-meteo.com/v1/forecast?latitude={lat}&longitude={lon}&timezone=auto&forecast_days=2\
         &daily=weather_code,temperature_2m_max,temperature_2m_min,precipitation_probability_max"
    ))?;
    let days = parse_days(&body).ok_or("Resposta da previsão ilegível.")?;
    let day = days.get(usize::from(tomorrow)).ok_or("Sem previsão para esse dia.")?;
    Ok(describe(&name, day, tomorrow))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn perguntas_e_respostas() {
        assert_eq!(asks("Jarvis, como tá o tempo?"), Some(false));
        assert_eq!(asks("vai chover amanhã?"), Some(true));
        assert_eq!(asks("não tenho tempo pra isso"), None);
        let (lat, _, n) = parse_place(r#"{"results":[{"latitude":-20.3,"longitude":-40.3,"name":"Cidade"}]}"#).unwrap();
        assert!(lat < 0.0 && n == "Cidade");
        assert!(parse_place("{}").is_none());
        let d = parse_days(r#"{"daily":{"weather_code":[61,0],"temperature_2m_max":[28.4,30],"temperature_2m_min":[21,22],"precipitation_probability_max":[70,null]}}"#).unwrap();
        assert_eq!(describe("Cidade", &d[0], false), "Hoje em Cidade: chuva, entre 21 e 28 graus, 70% de chance de chuva.");
        assert_eq!(d[1].rain_pct, 0);
        assert_eq!(encode("São Paulo"), "S%C3%A3o%20Paulo");
    }

    #[test]
    #[ignore]
    fn previsao_real() {
        let s = forecast("Brasília", false).unwrap();
        println!("TEMPO {s}");
        assert!(s.contains("graus"));
    }
}
