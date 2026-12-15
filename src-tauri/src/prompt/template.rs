//! Monta o prompt final (determinístico, sem IA): modelo do tipo + pedidos literais + o que ler antes.

use super::draft::{Draft, Kind};
use std::path::Path;

/// Quanto do TXT de preferências vai colado na versão para o claude.ai.
const PREFS_CAP: usize = 4000;

pub struct Context<'a> {
    /// Pasta de dados do JARVIS.
    pub data_dir: &'a Path,
    pub project_dir: Option<&'a Path>,
    pub preferences: &'a str,
    /// `true`: claude.ai não lê arquivos do PC, então as preferências vão coladas.
    pub for_web: bool,
}

pub fn template_file(kind: Kind) -> Option<&'static str> {
    match kind {
        Kind::Site => Some("modelo_a.txt"),
        Kind::Update => Some("modelo_b.txt"),
        Kind::Fix => Some("modelo_c.txt"),
        Kind::Design => Some("modelo_d.txt"),
        Kind::Tool => Some("modelo_e.txt"),
        Kind::General => None,
    }
}

pub fn build(draft: &Draft, model: &str, ctx: &Context) -> String {
    let mut out = String::new();
    if !model.trim().is_empty() {
        out.push_str("## Como trabalhar\n");
        out.push_str(model.trim());
        out.push_str("\n\n");
    }
    out.push_str("## Meus pedidos (nas minhas palavras)\n");
    for (i, item) in draft.items.iter().enumerate() {
        out.push_str(&format!("{}. {item}\n", i + 1));
    }
    out.push_str("\n## Antes de começar\n");
    if ctx.for_web {
        let prefs: String = ctx.preferences.chars().take(PREFS_CAP).collect();
        out.push_str("Siga as minhas preferências abaixo (só o que fizer sentido; o pedido atual prevalece):\n");
        out.push_str(prefs.trim());
        out.push('\n');
    } else {
        out.push_str(&format!(
            "- Leia `{}` (minhas preferências; só o que fizer sentido, o pedido atual prevalece).\n",
            ctx.data_dir.join("Preferencias.txt").display()
        ));
        out.push_str(&format!("- Olhe os arquivos de referência em `{}`.\n", ctx.data_dir.join("Referencias").display()));
        match ctx.project_dir {
            Some(p) => out.push_str(&format!("- Projeto: `{}`. Leia os arquivos atuais antes de alterar.\n", p.display())),
            None => out.push_str("- Se for um projeto existente, pergunte onde está antes de criar outro.\n"),
        }
    }
    if draft.kind == Kind::Tool {
        out.push_str(
            "\n## Função nova no JARVIS\nPrimeiro entregue a especificação, os riscos e uma estimativa de quanto isso gasta \
             da janela de 5 horas (em %). Só programe depois que eu autorizar.\n",
        );
    }
    out.push_str("\n## Regras\nNão invente dados, links, imagens ou recursos. Se algo não estiver claro, pergunte.\n");
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn draft(kind: Kind, items: &[&str]) -> Draft {
        let mut d = Draft::default();
        d.start(None);
        for i in items {
            d.add(i);
        }
        d.kind = kind;
        d
    }

    #[test]
    fn texto_literal_e_caminhos_para_o_claude_code() {
        let ctx = Context { data_dir: Path::new(r"C:\J"), project_dir: Some(Path::new(r"C:\P\LOJA")), preferences: "SEGREDO", for_web: false };
        let p = build(&draft(Kind::Site, &["quero um site pra padaria do Zé, sem 3D feio"]), "MODELO", &ctx);
        assert!(p.contains("1. quero um site pra padaria do Zé, sem 3D feio"));
        assert!(p.contains(r"C:\J\Preferencias.txt") && p.contains(r"C:\J\Referencias") && p.contains(r"C:\P\LOJA"));
        assert!(!p.contains("SEGREDO"), "não copia o TXT quando o Claude pode ler");
        assert!(!p.contains("Função nova"));
    }

    #[test]
    fn versao_web_cola_preferencias_e_ferramenta_pede_autorizacao() {
        let ctx = Context { data_dir: Path::new(r"C:\J"), project_dir: None, preferences: "- transições suaves", for_web: true };
        let p = build(&draft(Kind::Tool, &["modo foco"]), "", &ctx);
        assert!(p.contains("transições suaves") && !p.contains(r"C:\J"));
        assert!(p.contains("janela de 5 horas") && p.contains("autorizar"));
        assert!(!p.contains("Como trabalhar"));
    }
}
