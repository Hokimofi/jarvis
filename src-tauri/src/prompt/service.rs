//! Liga o Modo Prompt e a memória à voz (Gemini e local) e à interface.

use super::commands::{self, Command};
use super::draft::{Draft, Kind};
use super::template::{self, Context};
use crate::memory::folder::Folder;
use crate::AppState;
use serde::Serialize;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter, Manager};

const DRAFT_FILE: &str = "rascunho.json";
/// Depois de finalizar, "copia", "salva" e "abre no Claude" valem por este tempo.
const RESULT_TTL: Duration = Duration::from_secs(10 * 60);
pub const EVENT: &str = "jarvis://prompt";

#[derive(Debug, Clone)]
struct Output {
    /// Versão para o Claude Code / Desktop (manda ler as pastas).
    code: String,
    /// Versão para o claude.ai (preferências coladas).
    web: String,
    title: String,
    at: Instant,
}

#[derive(Default)]
pub struct PromptState {
    draft: Draft,
    loaded: bool,
    output: Option<Output>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Reply {
    pub ok: bool,
    pub message: String,
}

fn ok(m: impl Into<String>) -> Reply {
    Reply { ok: true, message: m.into() }
}
fn no(m: impl Into<String>) -> Reply {
    Reply { ok: false, message: m.into() }
}

fn state(app: &AppHandle) -> std::sync::MutexGuard<'_, PromptState> {
    app.state::<AppState>().inner().prompt.lock().unwrap()
}

/// `Documentos\JARVIS`, a menos que o Davi escolha outra pasta.
pub fn data_dir(app: &AppHandle) -> PathBuf {
    let chosen = app.state::<AppState>().settings.lock().unwrap().data_dir.clone();
    chosen.map(PathBuf::from).unwrap_or_else(|| app.path().document_dir().unwrap_or_else(|_| PathBuf::from(".")).join("JARVIS"))
}

pub fn folder(app: &AppHandle) -> Result<Folder, String> {
    Folder::open(&data_dir(app))
}

/// Projeto citado nos pedidos, entre as pastas reais de `Documentos\PROJETOS DO CLAUDE` (nada inventado).
fn match_project(root: &Path, items: &[String]) -> Option<PathBuf> {
    let said = crate::audio::resolve::fold(&items.join(" "));
    std::fs::read_dir(root)
        .ok()?
        .flatten()
        .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
        .filter_map(|e| {
            let name = crate::audio::resolve::fold(&e.file_name().to_string_lossy());
            (name.len() > 3 && !name.starts_with('_') && said.contains(&name)).then(|| (name.len(), e.path()))
        })
        .max_by_key(|p| p.0)
        .map(|p| p.1)
}

fn load(app: &AppHandle) {
    if state(app).loaded {
        return;
    }
    let saved = std::fs::read_to_string(data_dir(app).join("Prompts").join(DRAFT_FILE))
        .ok()
        .and_then(|s| serde_json::from_str::<Draft>(&s).ok());
    let mut s = state(app);
    if let Some(d) = saved {
        s.draft = d;
    }
    s.loaded = true;
}

fn persist(app: &AppHandle) {
    let Ok(f) = folder(app) else { return };
    let draft = state(app).draft.clone();
    let _ = crate::settings::save_json(&f.root().join("Prompts"), DRAFT_FILE, &draft);
    let _ = app.emit(EVENT, ());
}

/// (há rascunho aberto, comandos de controle valem)
pub fn mode(app: &AppHandle) -> (bool, bool) {
    load(app);
    let s = state(app);
    let recent = s.output.as_ref().is_some_and(|o| o.at.elapsed() < RESULT_TTL);
    (s.draft.active, s.draft.active || recent)
}

/// Fala do modo local (ou texto da aba): devolve `None` se não é assunto do Modo Prompt/memória.
pub fn heard(app: &AppHandle, text: &str) -> Option<Reply> {
    let (listening, commands_ok) = mode(app);
    if let Some(cmd) = commands::parse(text, listening) {
        return Some(run(app, cmd));
    }
    // Depois de finalizar, só copiar/salvar/abrir: fala comum não mexe no prompt pronto.
    if commands_ok
        && !listening
        && let Some(cmd @ (Command::Copy | Command::Save | Command::OpenClaude)) = commands::parse(text, true)
    {
        return Some(run(app, cmd));
    }
    if !listening || crate::audio::command::parse(text).is_some() {
        return None;
    }
    if commands::is_noise_in_mode(text) {
        return Some(ok("Continuo anotando."));
    }
    Some(run(app, Command::Note(text.to_string())))
}

/// Chamada de ferramenta do Gemini. O texto guardado é o que foi **falado** (`utterance`), quando houver.
pub fn tool(app: &AppHandle, action: &str, arg: &str, utterance: &str) -> Reply {
    load(app);
    let spoken = utterance.trim();
    let said = |fallback: &str| {
        // Transcrição bem mais curta que o que o modelo ouviu: chegou incompleta.
        if spoken.split_whitespace().count() * 5 < fallback.split_whitespace().count() * 3 {
            return fallback.to_string();
        }
        let parsed = match commands::parse(spoken, true) {
            Some(Command::Start(t)) => t,
            Some(Command::Note(t) | Command::ReplaceLast(t) | Command::Remember(t) | Command::Idea(t) | Command::Annotate(t)) => Some(t),
            _ => None,
        };
        parsed.unwrap_or_else(|| if spoken.is_empty() { fallback.to_string() } else { spoken.to_string() })
    };
    let cmd = match action {
        "iniciar" => {
            let t = said(arg);
            Command::Start((t.split_whitespace().count() > 3).then_some(t))
        }
        "anotar" => Command::Note(said(arg)),
        "trocar_ultimo" => Command::ReplaceLast(said(arg)),
        "retirar_ultimo" => Command::RemoveLast,
        "desfazer" => Command::Undo,
        "finalizar" => Command::Finish,
        "copiar" => Command::Copy,
        "salvar" => Command::Save,
        "abrir_claude" => Command::OpenClaude,
        "cancelar" => Command::Cancel,
        "lembrar" => Command::Remember(said(arg)),
        "ideia" => Command::Idea(said(arg)),
        "nota" => Command::Annotate(said(arg)),
        "buscar" => Command::Search(arg.to_string()),
        other => return no(format!("Ação desconhecida: {other}.")),
    };
    run(app, cmd)
}

pub fn run(app: &AppHandle, cmd: Command) -> Reply {
    load(app);
    let reply = apply(app, cmd);
    persist(app);
    reply
}

fn apply(app: &AppHandle, cmd: Command) -> Reply {
    match cmd {
        Command::Start(first) => {
            let draft = state(app).draft.clone();
            if !draft.active && draft.done && !draft.items.is_empty() {
                // O anterior já foi usado; ainda assim fica guardado antes de começar outro.
                let _ = folder(app).and_then(|f| f.write_new("Prompts\\descartados", &draft.title(), "txt", &draft.items.join("\n")));
            }
            let mut s = state(app);
            s.output = None;
            let n = {
                s.draft.start(first.as_deref());
                s.draft.items.len()
            };
            if n == 0 {
                ok("Modo prompt. Pode falar que eu anoto; diga finaliza quando terminar.")
            } else {
                ok(format!("Modo prompt. Anotado, {n} pedido(s). Pode continuar; diga finaliza quando terminar."))
            }
        }
        Command::Note(t) => {
            let mut s = state(app);
            if s.draft.add(&t) { ok(format!("Anotado. São {}.", s.draft.items.len())) } else { no("Não entendi o que anotar.") }
        }
        Command::RemoveLast => match state(app).draft.remove_last() {
            Some(t) => ok(format!("Retirei: {t}")),
            None => no("Não há nada anotado."),
        },
        Command::ReplaceLast(t) => {
            let mut s = state(app);
            if s.draft.replace_last(&t) {
                s.draft.active = true;
                ok("Troquei o último item.")
            } else {
                no("Não há item para trocar.")
            }
        }
        Command::Undo => {
            if state(app).draft.undo() { ok("Desfeito.") } else { no("Não há o que desfazer.") }
        }
        Command::Finish => finish(app),
        Command::Copy => match output(app) {
            Some(o) => match super::clipboard::set_text(&o.code) {
                Ok(()) => {
                    close(app);
                    ok("Copiado.")
                }
                Err(e) => no(e),
            },
            None => no("Finalize o prompt primeiro."),
        },
        Command::Save => match output(app) {
            Some(o) => match folder(app).and_then(|f| f.write_new("Prompts", &o.title, "md", &o.code)) {
                Ok(_) => {
                    close(app);
                    ok("Salvo na pasta Prompts.")
                }
                Err(e) => no(e),
            },
            None => no("Finalize o prompt primeiro."),
        },
        Command::OpenClaude => match output(app) {
            Some(o) => match super::clipboard::set_text(&o.web) {
                Ok(()) => {
                    let opened = std::process::Command::new("explorer.exe").arg("https://claude.ai/new").spawn().is_ok();
                    close(app);
                    if opened { ok("Abri o Claude e copiei o prompt; é só colar.") } else { no("Copiei, mas não consegui abrir o navegador.") }
                }
                Err(e) => no(e),
            },
            None => no("Finalize o prompt primeiro."),
        },
        Command::Cancel => {
            let draft = state(app).draft.clone();
            let kept = draft.items.is_empty()
                || folder(app)
                    .and_then(|f| f.write_new("Prompts\\descartados", &draft.title(), "txt", &draft.items.join("\n")))
                    .is_ok();
            if !kept {
                return no("Não consegui guardar o rascunho, então não cancelei.");
            }
            let mut s = state(app);
            s.draft = Draft::default();
            s.output = None;
            ok("Cancelei. O rascunho ficou em Prompts, pasta descartados.")
        }
        Command::Remember(t) => match folder(app).and_then(|f| f.add_preference(&t)) {
            Ok(()) => ok(format!("Anotei nas suas preferências: {t}")),
            Err(e) => no(e),
        },
        Command::Idea(t) => save_note(app, "Ideias", &t, "Ideia salva."),
        Command::Annotate(t) => save_note(app, "Anotacoes", &t, "Anotado."),
        Command::Search(q) => match folder(app) {
            Ok(f) => {
                let hits = f.search(&q, 8);
                if hits.is_empty() {
                    ok("Não achei nada sobre isso na sua pasta.")
                } else {
                    // Só os nomes: o conteúdo fica no PC.
                    let names: Vec<&str> = hits.iter().map(|h| h.file.as_str()).collect();
                    ok(format!("Achei em: {}.", names.join(", ")))
                }
            }
            Err(e) => no(e),
        },
    }
}

fn save_note(app: &AppHandle, sub: &str, text: &str, done: &str) -> Reply {
    if text.trim().is_empty() {
        return no("Diga o texto junto, por exemplo: salva essa ideia, app de delivery.");
    }
    let title: String = text.split_whitespace().take(7).collect::<Vec<_>>().join(" ");
    let body = format!("# {title}\n\n{}\n", text.trim());
    match folder(app).and_then(|f| f.write_new(sub, &title, "md", &body)) {
        Ok(_) => ok(done),
        Err(e) => no(e),
    }
}

fn output(app: &AppHandle) -> Option<Output> {
    state(app).output.clone()
}

/// Depois de copiar/salvar/abrir, fala solta deixa de ser anotada.
fn close(app: &AppHandle) {
    let mut s = state(app);
    s.draft.active = false;
    s.draft.done = true;
}

/// Edição feita no editor: é o texto que "copia", "salva" e "abre no Claude" passam a usar.
pub fn set_output(app: &AppHandle, text: &str) {
    let prefs = folder(app).map(|f| f.preferences()).unwrap_or_default();
    if let Some(o) = state(app).output.as_mut() {
        o.code = text.to_string();
        o.web = format!("{text}\n\n## Minhas preferências\n{}", prefs.trim());
        o.at = Instant::now();
    }
}

fn finish(app: &AppHandle) -> Reply {
    let draft = state(app).draft.clone();
    if draft.items.is_empty() {
        return no("Ainda não anotei nenhum pedido.");
    }
    let f = match folder(app) {
        Ok(f) => f,
        Err(e) => return no(e),
    };
    let project = app
        .path()
        .document_dir()
        .ok()
        .and_then(|d| match_project(&d.join("PROJETOS DO CLAUDE"), &draft.items));
    let model = template::template_file(draft.kind).map(|n| f.template(n)).unwrap_or_default();
    let prefs = f.preferences();
    let build = |for_web| {
        template::build(&draft, &model, &Context { data_dir: f.root(), project_dir: project.as_deref(), preferences: &prefs, for_web })
    };
    let out = Output { code: build(false), web: build(true), title: draft.title(), at: Instant::now() };
    {
        let mut s = state(app);
        s.output = Some(out);
        s.draft.active = false;
    }
    let a = app.clone();
    let _ = app.run_on_main_thread(move || crate::open_settings(&a, "prompt"));
    let kind = if draft.kind == Kind::Tool { " Ele pede autorização e estimativa de custo antes de programar." } else { "" };
    ok(format!("Prompt pronto, abri o editor.{kind} Diga copia, salva ou abre no Claude."))
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct View {
    pub active: bool,
    pub items: Vec<String>,
    pub output: Option<String>,
    pub versions: Vec<String>,
    pub data_dir: String,
}

pub fn view(app: &AppHandle) -> View {
    load(app);
    let versions = folder(app).map(|f| f.prompts()).unwrap_or_default();
    let s = state(app);
    View {
        active: s.draft.active,
        items: s.draft.items.clone(),
        output: s.output.as_ref().map(|o| o.code.clone()),
        versions,
        data_dir: data_dir(app).display().to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn projeto_real_citado() {
        let d = std::env::temp_dir().join(format!("jarvis-proj-{}", std::process::id()));
        for p in ["LOJA", "Padaria Beta", "_Backups"] {
            std::fs::create_dir_all(d.join(p)).unwrap();
        }
        let items = vec!["atualizar o site da padaria beta".to_string()];
        assert_eq!(match_project(&d, &items), Some(d.join("Padaria Beta")));
        assert_eq!(match_project(&d, &["um site novo de padaria".to_string()]), None);
        let _ = std::fs::remove_dir_all(&d);
    }
}
