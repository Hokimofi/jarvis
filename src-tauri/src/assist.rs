//! Perguntas respondidas no próprio PC, sem IA: estado do computador e projetos.

use crate::projects::{self, Ask};
use std::path::PathBuf;
use tauri::{AppHandle, Manager};

pub fn projects_root(app: &AppHandle) -> Result<PathBuf, String> {
    let root = app.path().document_dir().map_err(|e| e.to_string())?.join("PROJETOS DO CLAUDE");
    if root.is_dir() { Ok(root) } else { Err(format!("Não achei a pasta de projetos em {}.", root.display())) }
}

fn one(root: &std::path::Path, said: &str) -> Result<PathBuf, String> {
    let mut found = projects::find(root, said);
    match found.len() {
        0 => Err("Não achei um projeto com esse nome.".into()),
        1 => Ok(found.remove(0)),
        _ => {
            let names: Vec<String> = found.iter().filter_map(|p| p.file_name()).map(|n| n.to_string_lossy().into_owned()).collect();
            Err(format!("Achei mais de um: {}. Qual deles?", names.join(", ")))
        }
    }
}

pub fn open_dir(dir: &std::path::Path) -> Result<(), String> {
    std::process::Command::new("explorer.exe").arg(dir).spawn().map(|_| ()).map_err(|e| e.to_string())
}

/// `cloud`: a resposta será enviada ao Gemini.
pub fn project(app: &AppHandle, ask: Ask, cloud: bool) -> Result<String, String> {
    let root = projects_root(app)?;
    let name_of = |p: &std::path::Path| p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    match ask {
        Ask::List => {
            let all = projects::list(&root);
            if all.is_empty() {
                Ok("A pasta de projetos está vazia.".into())
            } else {
                Ok(format!("Você tem {} projetos: {}.", all.len(), all.join(", ")))
            }
        }
        Ask::Open(said) => {
            let p = one(&root, &said)?;
            open_dir(&p)?;
            Ok(format!("Abri a pasta de {}.", name_of(&p)))
        }
        Ask::Status(said) => {
            let p = match said {
                Some(s) => one(&root, &s)?,
                None => projects::latest(&root).ok_or("Não achei nenhum projeto com histórico.")?,
            };
            Ok(projects::describe(&name_of(&p), &projects::status(&p), cloud))
        }
    }
}

pub fn downloads(app: &AppHandle, ask: crate::downloads::Ask) -> String {
    // Extrair pode demorar: roda ao lado e avisa quando terminar.
    if ask == crate::downloads::Ask::Unzip
        && let Ok(dir) = app.path().download_dir()
    {
        let a = app.clone();
        std::thread::spawn(move || {
            let msg = crate::downloads::answer(&dir, ask).unwrap_or_else(|e| e);
            crate::notify(&a, &msg);
        });
        return "Estou extraindo; aviso quando terminar.".into();
    }
    match app.path().download_dir() {
        Ok(dir) => crate::downloads::answer(&dir, ask).unwrap_or_else(|e| e),
        Err(e) => e.to_string(),
    }
}

/// Abre um endereço http(s) no navegador padrão (sem passar pela linha de comando do Explorer).
fn open_url(url: &str) -> Result<(), ()> {
    use windows::core::{w, HSTRING};
    use windows::Win32::UI::Shell::ShellExecuteW;
    use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
    if !(url.starts_with("https://") || url.starts_with("http://")) {
        return Err(());
    }
    let r = unsafe { ShellExecuteW(None, w!("open"), &HSTRING::from(url), None, None, SW_SHOWNORMAL) };
    if r.0 as usize > 32 { Ok(()) } else { Err(()) }
}

/// Executa os passos de um modo e conta o que de fato aconteceu.
pub fn run_mode(app: &AppHandle, name: &str) -> String {
    use crate::modes::Step;
    let folder = match crate::prompt::service::folder(app) {
        Ok(f) => f,
        Err(e) => return e,
    };
    let modes = crate::modes::load(folder.root());
    let key = crate::audio::resolve::fold(name);
    let Some(steps) = modes.get(key.trim_start_matches("modo ").trim()) else { return "Não achei esse modo.".into() };
    let mut said = Vec::new();
    let mut failed = Vec::new();
    for step in steps {
        match step {
            Step::Audio(c) => {
                let out = crate::audio::service::run_text(app, c);
                if !out.ok {
                    failed.push(out.message);
                }
            }
            Step::Projeto(p) => {
                if let Err(e) = project(app, Ask::Open(p.clone()), false) {
                    failed.push(e);
                }
            }
            Step::Site(u) => {
                if open_url(u).is_err() {
                    failed.push(format!("Não abri {u}."));
                }
            }
            Step::Midia(m) => {
                let media = if m == "proxima" { crate::media::Media::Next } else { crate::media::Media::PlayPause };
                if let Err(e) = crate::media::send(media) {
                    failed.push(e);
                }
            }
            Step::Falar(t) => said.push(t.clone()),
        }
    }
    if failed.is_empty() {
        said.insert(0, format!("Modo {name} ativado."));
    } else {
        said.insert(0, format!("Modo {name}: não deu para fazer tudo. {}", failed.join(" ")));
    }
    said.join(" ")
}

pub fn weather(app: &AppHandle, tomorrow: bool) -> String {
    let city = app.state::<crate::AppState>().settings.lock().unwrap().city.clone();
    crate::weather::forecast(&city, tomorrow).unwrap_or_else(|e| e)
}

/// "bom dia", "resumo do dia"
pub fn asks_daily(text: &str) -> bool {
    let t = crate::audio::resolve::fold(text);
    let t = t.strip_prefix("ei jarvis ").or_else(|| t.strip_prefix("jarvis ")).unwrap_or(&t);
    ["resumo do dia", "me da o resumo do dia", "como esta meu dia", "o que tem pra hoje", "bom dia jarvis"].contains(&t)
}

/// Só o que o JARVIS sabe de verdade: hora, tempo (se houver cidade), lembretes e o último projeto.
pub fn daily(app: &AppHandle) -> String {
    let now = crate::daemons::now();
    let mut out = vec![format!("Hoje é dia {}/{}, são {:02}:{:02}.", now.day, now.month, now.hour, now.minute)];
    if !app.state::<crate::AppState>().settings.lock().unwrap().city.is_empty() {
        out.push(weather(app, false));
    }
    out.push(crate::daemons::list(app));
    if let Ok(p) = project(app, Ask::Status(None), true) {
        out.push(format!("Último projeto: {p}"));
    }
    out.join(" ")
}

/// Lembretes: criar, listar e cancelar por frase.
fn reminder(app: &AppHandle, text: &str) -> Option<String> {
    use crate::{daemons, reminders};
    if let Some(r) = reminders::parse(text, &daemons::now()) {
        return Some(daemons::add(app, r));
    }
    let t = crate::audio::resolve::fold(text);
    if t.ends_with("meus lembretes") {
        return Some(daemons::list(app));
    }
    t.strip_prefix("cancela o lembrete").map(|rest| daemons::cancel(app, rest.trim_start_matches(" de ").trim()))
}

/// `None`: não é assunto daqui.
pub fn heard(app: &AppHandle, text: &str) -> Option<String> {
    if let Some(r) = reminder(app, text) {
        return Some(r);
    }
    if crate::checkup::asks(text) {
        return Some(crate::checkup::summary(&crate::checkup::run(app)));
    }
    if let Some(tomorrow) = crate::weather::asks(text) {
        return Some(weather(app, tomorrow));
    }
    if asks_daily(text) {
        return Some(daily(app));
    }
    if let Some(a) = crate::downloads::asks(text) {
        return Some(downloads(app, a));
    }
    if let Ok(folder) = crate::prompt::service::folder(app)
        && let Some(name) = crate::modes::asks(text, &crate::modes::load(folder.root()))
    {
        return Some(run_mode(app, &name));
    }
    if let Some(m) = crate::media::parse(text) {
        return Some(crate::media::send(m).map(str::to_string).unwrap_or_else(|e| e));
    }
    if crate::claude_usage::asks(text) {
        let dir = app.state::<crate::AppState>().config_dir.clone();
        return Some(crate::claude_usage::describe(crate::claude_usage::read(&dir), crate::claude_usage::now_epoch()));
    }
    if crate::screen::asks_to_look(text).is_some() {
        return Some("Sem internet eu não consigo analisar a tela.".into());
    }
    if crate::cliphistory::asks(text) {
        return Some(crate::cliphistory::recall(text).unwrap_or_else(|e| e));
    }
    if crate::pc::is_status_question(text) {
        return Some(crate::pc::describe(&crate::pc::snapshot()));
    }
    let ask = projects::parse(text)?;
    // "onde parei na leitura" não é sobre um projeto: se o nome não existe e a palavra "projeto"
    // não foi dita, deixa a pergunta seguir para o modelo.
    if let Ask::Open(said) | Ask::Status(Some(said)) = &ask
        && !crate::audio::resolve::fold(text).contains("projeto")
        && projects_root(app).is_ok_and(|r| projects::find(&r, said).is_empty())
    {
        return None;
    }
    Some(project(app, ask, false).unwrap_or_else(|e| e))
}
