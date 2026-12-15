//! Vigias leves em uma thread só: lembretes vencidos, download concluído e uso do Claude.

use crate::reminders::{self, Now, Reminder};
use crate::AppState;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::Duration;
use tauri::{AppHandle, Manager};

const EVERY: Duration = Duration::from_secs(5);
const FILE: &str = "lembretes.json";

static LIST: Mutex<Option<Vec<Reminder>>> = Mutex::new(None);

#[cfg(windows)]
pub fn now() -> Now {
    let t = unsafe { windows::Win32::System::SystemInformation::GetLocalTime() };
    Now { year: t.wYear.into(), month: t.wMonth.into(), day: t.wDay.into(), hour: t.wHour.into(), minute: t.wMinute.into() }
}

fn with_list<T>(app: &AppHandle, f: impl FnOnce(&mut Vec<Reminder>) -> T) -> T {
    let dir = app.state::<AppState>().config_dir.clone();
    let mut guard = LIST.lock().unwrap_or_else(|e| e.into_inner());
    let list = guard.get_or_insert_with(|| load(&dir));
    let before = list.clone();
    let out = f(list);
    if *list != before {
        let _ = crate::settings::save_json(&dir, FILE, list);
    }
    out
}

/// Arquivo ilegível é guardado à parte (nunca sobrescrito às cegas).
fn load(dir: &Path) -> Vec<Reminder> {
    let path = dir.join(FILE);
    let Ok(body) = std::fs::read_to_string(&path) else { return Vec::new() };
    match serde_json::from_str(&body) {
        Ok(l) => l,
        Err(e) => {
            crate::debug::log(&format!("lembretes: arquivo inválido ({e}); guardado como .corrompido"));
            let _ = std::fs::rename(&path, path.with_extension("corrompido"));
            Vec::new()
        }
    }
}

/// Índices dos lembretes que contêm todas as palavras citadas (inteiras).
fn matching(list: &[Reminder], what: &str) -> Vec<usize> {
    let fold = crate::audio::resolve::fold;
    let what = fold(what);
    let words: Vec<&str> = what.split_whitespace().filter(|w| w.len() > 2).collect();
    if words.is_empty() {
        return Vec::new();
    }
    list.iter()
        .enumerate()
        .filter(|(_, r)| {
            let t = fold(&r.text);
            words.iter().all(|w| t.split_whitespace().any(|x| x == *w))
        })
        .map(|(i, _)| i)
        .collect()
}

pub fn add(app: &AppHandle, r: Reminder) -> String {
    let said = format!("Vou te lembrar de {} {}.", r.text, reminders::when(r.due, &now()));
    with_list(app, |l| {
        l.push(r);
        l.sort_by_key(|r| r.due);
    });
    said
}

pub fn list(app: &AppHandle) -> String {
    let n = now();
    let items = with_list(app, |l| l.iter().map(|r| format!("{} {}", r.text, reminders::when(r.due, &n))).collect::<Vec<_>>());
    if items.is_empty() { "Você não tem lembretes.".into() } else { format!("Seus lembretes: {}.", items.join("; ")) }
}

/// Cancela um só; na dúvida, pergunta qual.
pub fn cancel(app: &AppHandle, what: &str) -> String {
    let done = with_list(app, |l| match matching(l, what).as_slice() {
        [i] => Some(format!("Cancelei o lembrete de {}.", l.remove(*i).text)),
        // Sem dizer qual, só se houver um único.
        [] if what.trim().is_empty() && l.len() == 1 => Some(format!("Cancelei o lembrete de {}.", l.remove(0).text)),
        _ => None,
    });
    done.unwrap_or_else(|| format!("Qual deles? {}", list(app)))
}

/// Toque curto na saída do JARVIS (ou na padrão).
pub fn chime(app: &AppHandle) {
    use crate::audio::executor::AudioBackend;
    let chosen = crate::audio::service::effective_output(app);
    let id = chosen.or_else(|| {
        let eps = crate::audio::win::WinBackend::new().and_then(|mut b| b.endpoints()).ok()?;
        eps.iter().find(|e| e.flow == crate::audio::model::Flow::Render && e.default_console).map(|e| e.id.clone())
    });
    if let Some(id) = id {
        let _ = crate::audio::tone::play(&id);
    }
}

/// Fala com a voz local se estiver instalada; senão, só o toque.
fn say(app: &AppHandle, text: &str) {
    let state = app.state::<AppState>();
    let p = crate::local::manifest::paths(&crate::local::manifest::local_dir(&state.config_dir));
    let spoken = crate::local::tts::speak(&p.piper, &p.voice, text).and_then(|pcm| {
        let out = crate::audio::service::effective_output(app);
        let mut player = crate::voice::player::Player::open(out.as_deref(), |_| {}, |_| {})?;
        player.push_pcm16(&pcm);
        let t0 = std::time::Instant::now();
        while !player.is_idle() && t0.elapsed().as_secs() < 15 {
            std::thread::sleep(Duration::from_millis(50));
        }
        std::thread::sleep(Duration::from_millis(150));
        Ok(())
    });
    if spoken.is_err() {
        chime(app);
    }
}

/// Arquivo ainda sendo baixado?
fn partial(name: &str) -> bool {
    let n = name.to_lowercase();
    [".crdownload", ".part", ".partial", ".tmp", ".opdownload", ".download"].iter().any(|x| n.ends_with(x)) || n.starts_with("~$") || n.starts_with('.')
}

/// Lembra o que já existia; um arquivo novo conta como concluído quando o tamanho para de mudar.
#[derive(Default)]
pub struct Downloads {
    known: HashSet<PathBuf>,
    pending: HashMap<PathBuf, u64>,
    started: bool,
}

impl Downloads {
    /// Nomes que terminaram nesta passada.
    pub fn scan(&mut self, dir: &Path) -> Vec<String> {
        let mut done = Vec::new();
        for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
            let path = e.path();
            let name = e.file_name().to_string_lossy().into_owned();
            if self.known.contains(&path) || partial(&name) || !e.file_type().is_ok_and(|t| t.is_file()) {
                continue;
            }
            let size = e.metadata().map(|m| m.len()).unwrap_or(0);
            if !self.started {
                self.known.insert(path);
            } else if size > 0 && self.pending.get(&path) == Some(&size) {
                self.pending.remove(&path);
                self.known.insert(path);
                done.push(name);
            } else {
                self.pending.insert(path, size);
            }
        }
        self.started = true;
        done
    }
}

pub fn start(app: &AppHandle) {
    let app = app.clone();
    std::thread::spawn(move || {
        let mut downloads = Downloads::default();
        let mut usage = crate::claude_usage::Alerts::default();
        loop {
            let due = with_list(&app, |l| reminders::take_due(l, now().minutes()));
            for r in due {
                crate::notify(&app, &format!("Lembrete: {} ({})", r.text, reminders::clock(r.due)));
                chime(&app);
            }
            let s = app.state::<AppState>().settings.lock().unwrap_or_else(|e| e.into_inner()).clone();
            match app.path().download_dir() {
                Ok(dir) if s.download_sound => {
                    if !downloads.scan(&dir).is_empty() {
                        chime(&app); // só o barulhinho, sem fala nem janela
                    }
                }
                _ => downloads = Downloads::default(),
            }
            let dir = app.state::<AppState>().config_dir.clone();
            if let Some(u) = crate::claude_usage::read(&dir) {
                for said in usage.check(u, crate::claude_usage::now_epoch()) {
                    crate::notify(&app, &said);
                    say(&app, &said);
                }
            }
            std::thread::sleep(EVERY);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cancela_so_o_certo_e_guarda_arquivo_ruim() {
        let l = vec![Reminder { text: "beber água".into(), due: 1 }, Reminder { text: "comprar água e pão".into(), due: 2 }];
        assert_eq!(matching(&l, "beber"), vec![0]);
        assert_eq!(matching(&l, "água").len(), 2);
        assert!(matching(&l, "a").is_empty() && matching(&l, "").is_empty());
        let d = std::env::temp_dir().join(format!("jarvis-lemb-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        std::fs::write(d.join(FILE), "lixo").unwrap();
        assert!(load(&d).is_empty());
        assert!(d.join("lembretes.corrompido").is_file() && !d.join(FILE).exists());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn download_so_quando_para_de_crescer() {
        let d = std::env::temp_dir().join(format!("jarvis-dl-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        std::fs::write(d.join("antigo.zip"), b"x").unwrap();
        let mut w = Downloads::default();
        assert!(w.scan(&d).is_empty(), "o que já existia não conta");
        std::fs::write(d.join("novo.zip"), b"12").unwrap();
        std::fs::write(d.join("video.mp4.crdownload"), b"1").unwrap();
        assert!(w.scan(&d).is_empty());
        std::fs::write(d.join("novo.zip"), b"1234").unwrap();
        assert!(w.scan(&d).is_empty(), "ainda crescendo");
        assert_eq!(w.scan(&d), vec!["novo.zip".to_string()]);
        assert!(w.scan(&d).is_empty());
        let _ = std::fs::remove_dir_all(&d);
    }
}
