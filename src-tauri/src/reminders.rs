//! Lembretes locais: notificação e toque na hora marcada, mesmo depois de reiniciar (dependem do
//! PC ligado). Horários sempre no relógio local.

use crate::audio::resolve::fold;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Reminder {
    pub text: String,
    /// Minutos desde 1970 no relógio local.
    pub due: i64,
}

#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Now {
    pub year: i64,
    pub month: i64,
    pub day: i64,
    pub hour: i64,
    pub minute: i64,
}

/// Dias desde 1970-01-01 (calendário gregoriano; algoritmo de Howard Hinnant).
fn days(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let mp = (m + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

impl Now {
    pub fn minutes(&self) -> i64 {
        days(self.year, self.month, self.day) * 1440 + self.hour * 60 + self.minute
    }
}

/// "AAAA-MM-DD HH:MM" (vindo do Gemini) → minutos locais.
pub fn parse_stamp(s: &str) -> Option<i64> {
    let (date, time) = s.trim().split_once([' ', 'T'])?;
    let d: Vec<i64> = date.split('-').map(|x| x.parse().ok()).collect::<Option<_>>()?;
    let t: Vec<i64> = time.split(':').take(2).map(|x| x.parse().ok()).collect::<Option<_>>()?;
    let ok = d.len() == 3 && t.len() == 2 && (1..=12).contains(&d[1]) && (1..=31).contains(&d[2]) && (0..24).contains(&t[0]) && (0..60).contains(&t[1]);
    ok.then(|| days(d[0], d[1], d[2]) * 1440 + t[0] * 60 + t[1])
}

/// Hora do dia de um horário, para falar ("14:30").
pub fn clock(due: i64) -> String {
    let m = due.rem_euclid(1440);
    format!("{:02}:{:02}", m / 60, m % 60)
}

/// "hoje às 14:30", "amanhã às 09:00" ou a data.
pub fn when(due: i64, now: &Now) -> String {
    match due.div_euclid(1440) - now.minutes().div_euclid(1440) {
        0 => format!("hoje às {}", clock(due)),
        1 => format!("amanhã às {}", clock(due)),
        n => format!("daqui a {n} dias, às {}", clock(due)),
    }
}

fn number(w: &str) -> Option<i64> {
    w.parse().ok().or_else(|| {
        let words = ["um", "dois", "tres", "quatro", "cinco", "seis", "sete", "oito", "nove", "dez", "onze", "doze"];
        match w {
            "uma" => Some(1),
            "duas" => Some(2),
            "quinze" => Some(15),
            "vinte" => Some(20),
            "trinta" => Some(30),
            _ => words.iter().position(|x| *x == w).map(|i| i as i64 + 1),
        }
    })
}

/// Momento citado na frase e as posições (palavras) que ele ocupa.
fn find_time(w: &[String], now: &Now) -> Option<(i64, usize, usize)> {
    let at = |i: usize| w.get(i).map(String::as_str).unwrap_or("");
    for i in 0..w.len() {
        // "em 10 minutos", "daqui a 2 horas", "em meia hora"
        let start = match (at(i), at(i + 1)) {
            ("daqui", "a") => Some(i + 2),
            ("em", _) => Some(i + 1),
            _ => None,
        };
        if let Some(j) = start {
            if at(j) == "meia" && at(j + 1) == "hora" {
                return Some((now.minutes() + 30, i, j + 2));
            }
            if let Some(n) = number(at(j)) {
                let unit = match at(j + 1) {
                    "minuto" | "minutos" | "min" => Some(1),
                    "hora" | "horas" => Some(60),
                    "dia" | "dias" => Some(1440),
                    _ => None,
                };
                if let Some(u) = unit {
                    return Some((now.minutes() + n * u, i, j + 2));
                }
            }
        }
    }
    // "[hoje|amanhã] às 9 [e meia] [da noite]", "às 18h", "18:30"
    let tomorrow = w.iter().position(|x| x == "amanha");
    for i in 0..w.len() {
        if at(i) != "as" && at(i) != "a" {
            continue;
        }
        let tok = at(i + 1).trim_end_matches('h');
        let (mut h, mut m) = match tok.split_once([':', 'h']) {
            Some((h, m)) => (number(h)?, m.parse().ok()?),
            None => match number(tok) {
                Some(h) => (h, 0),
                None => continue,
            },
        };
        let mut end = i + 2;
        if matches!(at(end), "horas" | "hora" | "h") {
            end += 1;
        }
        if at(end) == "e" && at(end + 1) == "meia" {
            m = 30;
            end += 2;
        }
        if at(end) == "da" && matches!(at(end + 1), "tarde" | "noite" | "manha") {
            if at(end + 1) != "manha" && h < 12 {
                h += 12;
            }
            end += 2;
        }
        if !(0..24).contains(&h) || !(0..60).contains(&m) {
            continue;
        }
        let day_start = now.minutes() - (now.hour * 60 + now.minute);
        let mut due = day_start + h * 60 + m;
        if tomorrow.is_some() {
            due += 1440;
        } else if due <= now.minutes() {
            due += 1440; // hora já passou: fica para amanhã
        }
        let mut from = i;
        if from > 0 && matches!(at(from - 1), "amanha" | "hoje") {
            from -= 1;
        }
        return Some((due, from, end));
    }
    None
}

/// "me lembra de ligar pro Zé amanhã às 9" → ("ligar pro Zé", minutos). O texto mantém os acentos.
pub fn parse(text: &str, now: &Now) -> Option<Reminder> {
    let original: Vec<&str> = text.split_whitespace().collect();
    let w: Vec<String> = original.iter().map(|o| fold(o).replace(' ', "")).collect();
    // `fold` tira a pontuação; horários como "18:30" precisam dos dois pontos.
    let w: Vec<String> = w
        .iter()
        .zip(&original)
        .map(|(f, o)| if o.contains(':') { o.trim_matches(|c: char| !c.is_alphanumeric()).to_lowercase() } else { f.clone() })
        .collect();
    let verb = w.iter().position(|x| matches!(x.as_str(), "lembra" | "lembre"))?;
    if verb == 0 || w[verb - 1] != "me" {
        return None;
    }
    let (due, from, to) = find_time(&w, now)?;
    let mut rest: Vec<&str> = Vec::new();
    for (i, o) in original.iter().enumerate().skip(verb + 1) {
        if i >= from && i < to || matches!(w[i].as_str(), "amanha" | "hoje") {
            continue;
        }
        rest.push(o);
    }
    while rest.first().is_some_and(|x| matches!(fold(x).as_str(), "de" | "que" | "para" | "pra")) {
        rest.remove(0);
    }
    let text = rest.join(" ").trim_matches(|c: char| !c.is_alphanumeric()).to_string();
    (!text.is_empty()).then_some(Reminder { text, due })
}

/// Separa os que venceram.
pub fn take_due(list: &mut Vec<Reminder>, now: i64) -> Vec<Reminder> {
    let (due, later): (Vec<_>, Vec<_>) = std::mem::take(list).into_iter().partition(|r| r.due <= now);
    *list = later;
    due
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOW: Now = Now { year: 2026, month: 12, day: 15, hour: 14, minute: 0 };

    fn p(s: &str) -> Option<(String, String)> {
        parse(s, &NOW).map(|r| (r.text, when(r.due, &NOW)))
    }

    #[test]
    fn datas() {
        assert_eq!(days(1970, 1, 1), 0);
        assert_eq!(days(2026, 12, 15) - days(2026, 12, 14), 1);
        assert_eq!(days(2027, 1, 1) - days(2026, 12, 31), 1);
        assert_eq!(parse_stamp("2026-12-15 14:30"), Some(NOW.minutes() + 30));
        assert_eq!(parse_stamp("2026-13-01 10:00"), None);
        assert_eq!(parse_stamp("amanhã"), None);
    }

    #[test]
    fn frases() {
        assert_eq!(p("me lembra de beber água em 10 minutos"), Some(("beber água".into(), "hoje às 14:10".into())));
        assert_eq!(p("Jarvis, me lembra daqui a meia hora de tirar o bolo"), Some(("tirar o bolo".into(), "hoje às 14:30".into())));
        assert_eq!(p("me lembra de ligar pro Zé amanhã às 9"), Some(("ligar pro Zé".into(), "amanhã às 09:00".into())));
        assert_eq!(p("me lembre às 18:30 de sair"), Some(("sair".into(), "hoje às 18:30".into())));
        assert_eq!(p("me lembra às 8 da noite de jantar"), Some(("jantar".into(), "hoje às 20:00".into())));
        assert_eq!(p("me lembra de acordar às 7"), Some(("acordar".into(), "amanhã às 07:00".into())), "já passou hoje");
        assert_eq!(p("me lembra de comprar pão"), None, "sem horário não inventa");
        assert_eq!(p("você lembra do projeto em 2 dias?"), None);
    }

    #[test]
    fn vencidos_saem_da_lista() {
        let mut l = vec![Reminder { text: "a".into(), due: 10 }, Reminder { text: "b".into(), due: 30 }];
        assert_eq!(take_due(&mut l, 20).len(), 1);
        assert_eq!(l.len(), 1);
    }
}
