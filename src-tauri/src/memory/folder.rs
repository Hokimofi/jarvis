//! Pasta de dados do Davi (`Documentos\JARVIS`): criada no primeiro uso, nunca sobrescreve arquivo,
//! só grava dentro dela. Memória simplificada em arquivos de texto.

use crate::audio::resolve::fold;
use std::io::Write;
use std::path::{Path, PathBuf};

pub const SUBDIRS: [&str; 6] = ["Referencias", "Prompts", "Prompts\\Modelos", "Prompts\\descartados", "Ideias", "Anotacoes"];
pub const PREFERENCES: &str = "Preferencias.txt";

pub const TEMPLATES: [(&str, &str); 5] = [
    ("modelo_a.txt", include_str!("../../resources/prompt/modelo_a.txt")),
    ("modelo_b.txt", include_str!("../../resources/prompt/modelo_b.txt")),
    ("modelo_c.txt", include_str!("../../resources/prompt/modelo_c.txt")),
    ("modelo_d.txt", include_str!("../../resources/prompt/modelo_d.txt")),
    ("modelo_e.txt", include_str!("../../resources/prompt/modelo_e.txt")),
];
const DEFAULT_PREFERENCES: &str = include_str!("../../resources/prompt/preferencias.txt");

#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct Hit {
    pub file: String,
    pub snippet: String,
}

#[derive(Debug, Clone)]
pub struct Folder {
    root: PathBuf,
}

/// Nome de arquivo seguro: sem caminho, sem nomes reservados do Windows, sem ponto/espaço nas pontas.
pub fn safe_name(title: &str) -> String {
    let cleaned: String = title
        .chars()
        .map(|c| if c.is_alphanumeric() || c == '-' || c == '_' { c } else { ' ' })
        .collect();
    let joined = cleaned.split_whitespace().collect::<Vec<_>>().join(" ");
    let short: String = joined.chars().take(50).collect();
    let short = short.trim().to_string();
    if short.is_empty() {
        return "sem-titulo".into();
    }
    let up = short.to_ascii_uppercase();
    let reserved = matches!(up.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        || (up.len() == 4 && (up.starts_with("COM") || up.starts_with("LPT")) && up.ends_with(|c: char| c.is_ascii_digit()));
    if reserved { format!("_{short}") } else { short }
}

/// "2026-12-15-1430" no relógio local.
pub fn stamp() -> String {
    #[cfg(windows)]
    {
        let t = unsafe { windows::Win32::System::SystemInformation::GetLocalTime() };
        format!("{}-{:02}-{:02}-{:02}{:02}", t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute)
    }
    #[cfg(not(windows))]
    {
        String::from("0000-00-00-0000")
    }
}

impl Folder {
    /// Abre (criando o que faltar). Arquivos existentes ficam como estão.
    pub fn open(root: &Path) -> Result<Self, String> {
        let err = |e: std::io::Error| format!("Não consegui usar a pasta {}: {e}", root.display());
        for d in SUBDIRS {
            std::fs::create_dir_all(root.join(d)).map_err(err)?;
        }
        let f = Folder { root: root.to_path_buf() };
        f.seed(Path::new(PREFERENCES), DEFAULT_PREFERENCES).map_err(err)?;
        for (name, body) in TEMPLATES {
            f.seed(&Path::new("Prompts\\Modelos").join(name), body).map_err(err)?;
        }
        Ok(f)
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    fn seed(&self, rel: &Path, body: &str) -> std::io::Result<()> {
        match std::fs::OpenOptions::new().write(true).create_new(true).open(self.root.join(rel)) {
            Ok(mut f) => f.write_all(body.as_bytes()),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => Ok(()),
            Err(e) => Err(e),
        }
    }

    /// Subpasta que continua dentro da pasta de dados (um atalho/junção para fora é recusado).
    fn inside(&self, sub: &str) -> Result<PathBuf, String> {
        let dir = self.root.join(sub);
        let real = dir.canonicalize().map_err(|e| e.to_string())?;
        let root = self.root.canonicalize().map_err(|e| e.to_string())?;
        if real.starts_with(root) { Ok(dir) } else { Err(format!("A pasta {sub} aponta para fora da pasta do JARVIS.")) }
    }

    /// Grava um arquivo novo datado; se já existir, numera. Nunca sobrescreve.
    pub fn write_new(&self, sub: &str, title: &str, ext: &str, body: &str) -> Result<PathBuf, String> {
        let dir = self.inside(sub)?;
        let base = format!("{} {}", stamp(), safe_name(title));
        for n in 1..100 {
            let name = if n == 1 { format!("{base}.{ext}") } else { format!("{base} ({n}).{ext}") };
            let path = dir.join(name);
            match std::fs::OpenOptions::new().write(true).create_new(true).open(&path) {
                Ok(mut f) => {
                    f.write_all(body.as_bytes()).and_then(|()| f.sync_all()).map_err(|e| e.to_string())?;
                    return Ok(path);
                }
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(e) => return Err(e.to_string()),
            }
        }
        Err("Muitos arquivos com o mesmo nome.".into())
    }

    /// Acrescenta uma preferência no fim do TXT (modo append: não apaga edições do Davi).
    pub fn add_preference(&self, line: &str) -> Result<(), String> {
        let line = line.split_whitespace().collect::<Vec<_>>().join(" ");
        if line.is_empty() {
            return Err("Não entendi o que lembrar.".into());
        }
        let mut f = std::fs::OpenOptions::new().append(true).create(true).open(self.root.join(PREFERENCES)).map_err(|e| e.to_string())?;
        f.write_all(format!("- {line}\n").as_bytes()).and_then(|()| f.sync_all()).map_err(|e| e.to_string())
    }

    pub fn preferences(&self) -> String {
        std::fs::read_to_string(self.root.join(PREFERENCES)).unwrap_or_default()
    }

    /// Modelo de prompt: o arquivo da pasta (editável) ou o embutido.
    pub fn template(&self, name: &str) -> String {
        std::fs::read_to_string(self.root.join("Prompts\\Modelos").join(name)).ok().filter(|s| !s.trim().is_empty()).unwrap_or_else(|| {
            TEMPLATES.iter().find(|t| t.0 == name).map(|t| t.1.to_string()).unwrap_or_default()
        })
    }

    /// Versões salvas de prompts, mais novas primeiro.
    pub fn prompts(&self) -> Vec<String> {
        let mut out: Vec<String> = std::fs::read_dir(self.root.join("Prompts"))
            .into_iter()
            .flatten()
            .flatten()
            .filter(|e| e.file_type().is_ok_and(|t| t.is_file()))
            .filter_map(|e| e.file_name().into_string().ok())
            .filter(|n| n.ends_with(".md"))
            .collect();
        out.sort_by(|a, b| b.cmp(a));
        out
    }

    pub fn read_prompt(&self, name: &str) -> Result<String, String> {
        if !self.prompts().iter().any(|n| n == name) {
            return Err("Prompt não encontrado.".into());
        }
        std::fs::read_to_string(self.root.join("Prompts").join(name)).map_err(|e| e.to_string())
    }

    /// Procura as palavras nos textos da pasta (sem acento/maiúsculas). Links não são seguidos.
    pub fn search(&self, query: &str, max: usize) -> Vec<Hit> {
        let words: Vec<String> = fold(query).split_whitespace().filter(|w| w.len() > 2).map(str::to_string).collect();
        let mut hits = Vec::new();
        if words.is_empty() {
            return hits;
        }
        let mut stack = vec![(self.root.clone(), 0)];
        while let Some((dir, depth)) = stack.pop() {
            for e in std::fs::read_dir(&dir).into_iter().flatten().flatten() {
                let Ok(kind) = e.file_type() else { continue };
                let path = e.path();
                if kind.is_dir() && depth < 2 && e.file_name() != "descartados" && e.file_name() != "Modelos" {
                    stack.push((path, depth + 1));
                    continue;
                }
                let is_text = path.extension().is_some_and(|x| x.eq_ignore_ascii_case("txt") || x.eq_ignore_ascii_case("md"));
                if !kind.is_file() || !is_text || e.metadata().is_ok_and(|m| m.len() > 256 * 1024) {
                    continue;
                }
                let body = std::fs::read_to_string(&path).unwrap_or_default();
                let name = fold(&e.file_name().to_string_lossy());
                let line = body.lines().find(|l| words.iter().any(|w| fold(l).contains(w.as_str())));
                if line.is_some() || words.iter().any(|w| name.contains(w.as_str())) {
                    let rel = path.strip_prefix(&self.root).unwrap_or(&path).display().to_string();
                    hits.push(Hit { file: rel, snippet: line.unwrap_or_default().trim().chars().take(160).collect() });
                }
            }
        }
        hits.sort_by(|a, b| a.file.cmp(&b.file));
        hits.truncate(max);
        hits
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("jarvis-pasta-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        d
    }

    #[test]
    fn nomes_seguros() {
        assert_eq!(safe_name("../../Windows\\x: y?"), "Windows x y");
        assert_eq!(safe_name("CON"), "_CON");
        assert_eq!(safe_name("com1"), "_com1");
        assert_eq!(safe_name("  ... "), "sem-titulo");
        assert!(safe_name(&"a".repeat(200)).len() <= 50);
    }

    #[test]
    fn cria_sem_sobrescrever_e_busca_sem_acento() {
        let d = tmp("a");
        let f = Folder::open(&d).unwrap();
        assert!(f.preferences().contains("PERFIL DE DESENVOLVIMENTO"));
        std::fs::write(d.join(PREFERENCES), "meu texto\n").unwrap();
        let f = Folder::open(&d).unwrap();
        assert_eq!(f.preferences(), "meu texto\n", "reabrir não sobrescreve");
        f.add_preference("  gosto de   transições suaves ").unwrap();
        assert_eq!(f.preferences(), "meu texto\n- gosto de transições suaves\n");
        let a = f.write_new("Ideias", "Padaria", "md", "ideia de padaria com animação").unwrap();
        let b = f.write_new("Ideias", "Padaria", "md", "outra").unwrap();
        assert_ne!(a, b);
        let hits = f.search("animacao", 5);
        assert_eq!(hits.len(), 1, "{hits:?}");
        assert!(hits[0].snippet.contains("animação"));
        assert!(f.read_prompt("..\\x.md").is_err());
        let _ = std::fs::remove_dir_all(&d);
    }
}
