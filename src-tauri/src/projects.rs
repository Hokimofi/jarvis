//! Projetos reais do Davi (`Documentos\PROJETOS DO CLAUDE`), só leitura: listar, abrir a pasta e dizer
//! "onde parei" (git e PROGRESS/README). Nada é criado, alterado ou inventado.

use crate::audio::resolve::fold;
use std::path::{Path, PathBuf};
use std::process::Command;

#[derive(Debug, Clone, PartialEq)]
pub enum Ask {
    List,
    Open(String),
    Status(Option<String>),
}

#[derive(Debug, Clone, Default, serde::Serialize)]
pub struct Status {
    pub branch: Option<String>,
    /// Arquivos com mudanças não salvas no git.
    pub changes: usize,
    pub commits: Vec<String>,
    pub notes: Option<String>,
}

pub fn list(root: &Path) -> Vec<String> {
    let mut out: Vec<String> = std::fs::read_dir(root)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
        .filter_map(|e| e.file_name().into_string().ok())
        .filter(|n| !n.starts_with('_') && !n.starts_with('.'))
        .collect();
    out.sort_by_key(|n| fold(n));
    out
}

/// Projetos que combinam com o que foi falado: nome inteiro citado ou, senão, palavras do nome.
pub fn find(root: &Path, said: &str) -> Vec<PathBuf> {
    let said = fold(said);
    let words: Vec<&str> = said.split_whitespace().collect();
    let mut best: (usize, Vec<PathBuf>) = (0, Vec::new());
    for name in list(root) {
        let n = fold(&name);
        let score = if n.len() > 2 && said.contains(&n) {
            1000 + n.len()
        } else {
            n.split_whitespace().filter(|w| w.len() > 3 && words.contains(w)).count()
        };
        if score > best.0 {
            best = (score, vec![root.join(name)]);
        } else if score > 0 && score == best.0 {
            best.1.push(root.join(name));
        }
    }
    best.1
}

/// Pedido sobre projetos, em pt-BR. O nome vem como foi dito.
pub fn parse(text: &str) -> Option<Ask> {
    let t = fold(text);
    let t = t.strip_prefix("ei jarvis ").or_else(|| t.strip_prefix("jarvis ")).unwrap_or(&t);
    const LIST: [&str; 8] = [
        "quais projetos eu tenho", "quais projetos tenho", "quais sao os meus projetos", "quais sao meus projetos",
        "lista os projetos", "lista os meus projetos", "lista meus projetos", "meus projetos",
    ];
    if LIST.contains(&t) {
        return Some(Ask::List);
    }
    for p in ["abre o projeto ", "abrir o projeto ", "abre a pasta do projeto ", "abre a pasta do "] {
        if let Some(rest) = t.strip_prefix(p) {
            return Some(Ask::Open(rest.to_string()));
        }
    }
    for p in ["como esta o projeto ", "como ta o projeto ", "onde parei no projeto ", "onde parei no ", "onde parei na ", "onde paramos no ", "situacao do projeto "] {
        if let Some(rest) = t.strip_prefix(p) {
            return Some(Ask::Status(Some(rest.to_string())));
        }
    }
    if ["onde parei", "onde paramos", "onde eu parei", "onde a gente parou"].contains(&t) {
        return Some(Ask::Status(None));
    }
    None
}

/// Um `.git/config` de pasta baixada pode definir filtros que o `status` executaria.
fn has_local_filters(dir: &Path) -> bool {
    git(dir, &["config", "--show-scope", "--get-regexp", "^filter\\."])
        .is_some_and(|o| o.lines().any(|l| l.starts_with("local") || l.starts_with("worktree")))
}

/// git só para leitura, sem executar hooks ou monitores configurados no repositório.
fn git(dir: &Path, args: &[&str]) -> Option<String> {
    let mut c = Command::new("git");
    c.arg("-C").arg(dir).args(["--no-optional-locks", "-c", "core.fsmonitor=false", "-c", "core.hooksPath=NUL", "-c", "log.showSignature=false"])
        .args(args);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        c.creation_flags(0x0800_0000);
    }
    let out = c.output().ok()?;
    out.status.success().then(|| String::from_utf8_lossy(&out.stdout).trim_end().to_string())
}

pub fn status(dir: &Path) -> Status {
    let mut s = Status::default();
    if dir.join(".git").exists() {
        s.branch = git(dir, &["rev-parse", "--abbrev-ref", "HEAD"]);
        if !has_local_filters(dir) {
            s.changes = git(dir, &["status", "--porcelain"]).map(|o| o.lines().count()).unwrap_or(0);
        }
        s.commits = git(dir, &["log", "-3", "--pretty=%s"]).map(|o| o.lines().map(str::to_string).collect()).unwrap_or_default();
    }
    s.notes = ["PROGRESS.md", "README.md"].iter().find_map(|f| {
        let body = std::fs::read_to_string(dir.join(f)).ok()?;
        let head: Vec<&str> = body.lines().map(str::trim).filter(|l| !l.is_empty()).take(8).collect();
        (!head.is_empty()).then(|| head.join("\n").chars().take(700).collect())
    });
    s
}

/// Projeto mexido por último (último commit ou anotação).
pub fn latest(root: &Path) -> Option<PathBuf> {
    list(root)
        .into_iter()
        .map(|n| root.join(n))
        .filter_map(|p| {
            let t = [".git/index", ".git/HEAD", "PROGRESS.md"].iter().filter_map(|f| std::fs::metadata(p.join(f)).and_then(|m| m.modified()).ok()).max()?;
            Some((t, p))
        })
        .max_by_key(|x| x.0)
        .map(|x| x.1)
}

/// Resposta falada: curta; os detalhes ficam na aba Projetos. `cloud`: a frase vai para o Gemini,
/// então não leva conteúdo de arquivos.
pub fn describe(name: &str, s: &Status, cloud: bool) -> String {
    let mut out = format!("{name}: ");
    match (&s.branch, s.commits.first()) {
        (Some(b), Some(c)) => {
            out.push_str(&format!("o último registro foi \"{c}\", na branch {b}."));
            if s.changes > 0 {
                out.push_str(&format!(" Há {} arquivo(s) com mudanças ainda não salvas no git.", s.changes));
            }
        }
        _ => match s.notes.as_ref().filter(|_| !cloud) {
            Some(n) => out.push_str(&n.lines().take(3).collect::<Vec<_>>().join(" ").replace('#', "")),
            None if s.notes.is_some() => out.push_str("não tem histórico no git; as anotações estão na aba Projetos."),
            None => out.push_str("não tem git nem anotações, então não sei onde você parou."),
        },
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp() -> PathBuf {
        let d = std::env::temp_dir().join(format!("jarvis-projetos-{}-{:?}", std::process::id(), std::thread::current().id()));
        let _ = std::fs::remove_dir_all(&d);
        for p in ["LOJA", "Padaria Beta", "Padaria Alfa", "_Backups"] {
            std::fs::create_dir_all(d.join(p)).unwrap();
        }
        d
    }

    #[test]
    fn lista_e_acha_so_o_que_existe() {
        let d = tmp();
        assert_eq!(list(&d), vec!["LOJA", "Padaria Alfa", "Padaria Beta"]);
        assert_eq!(find(&d, "o site da padaria beta"), vec![d.join("Padaria Beta")]);
        assert_eq!(find(&d, "padaria").len(), 2, "ambíguo: pergunta qual");
        assert_eq!(find(&d, "loja"), vec![d.join("LOJA")]);
        assert!(find(&d, "farmacia").is_empty());
        std::fs::write(d.join("LOJA").join("README.md"), "# Loja\n\nSite em produção.\n").unwrap();
        let s = status(&d.join("LOJA"));
        assert!(describe("LOJA", &s, false).contains("Site em produção"));
        assert!(!describe("LOJA", &s, true).contains("Site em produção"), "conteúdo não vai para a nuvem");
        assert!(describe("x", &Status::default(), false).contains("não sei"));
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn pedidos() {
        assert_eq!(parse("Jarvis, quais projetos eu tenho?"), Some(Ask::List));
        assert_eq!(parse("Abre o projeto Loja."), Some(Ask::Open("loja".into())));
        assert_eq!(parse("onde parei no padaria beta"), Some(Ask::Status(Some("padaria beta".into()))));
        assert_eq!(parse("onde eu parei?"), Some(Ask::Status(None)));
        assert_eq!(parse("abre o navegador"), None);
        assert_eq!(parse("onde parei o carro?"), None);
        assert_eq!(parse("meus projetos de vida são grandes"), None);
    }
}
