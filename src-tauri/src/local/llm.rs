//! Conversa com o modelo local (llama.cpp `llama-server`, API compatível com OpenAI em 127.0.0.1).
//! Mesmo papel do Gemini, mesma ferramenta de áudio; o argumento é pedido em português simples
//! porque a medição mostrou o Qwen escrevendo "volume up 10%" sem exemplos.

use serde_json::{json, Value};

pub const TOOL_AUDIO: &str = "comando_audio";

#[derive(Debug, Clone, PartialEq)]
pub enum Reply {
    Text(String),
    /// (id, comando em português)
    Tool(String, String),
}

#[derive(Debug, Clone)]
pub struct Turn {
    pub role: &'static str,
    pub content: String,
}

pub fn tools() -> Value {
    json!([{
        "type": "function",
        "function": {
            "name": TOOL_AUDIO,
            "description": "Executa no PC um comando de áudio e devolve o resultado real. O argumento é SEMPRE uma frase \
                curta em português do Brasil, como o usuário falaria. Exemplos: 'volume 40%', 'aumenta o volume em 10', \
                'silencia o Spotify', 'usa a caixa JBL', 'volta pro fone', 'quais saídas estão disponíveis?', \
                'volta como estava'. Nunca use inglês, hífens ou códigos.",
            "parameters": {
                "type": "object",
                "properties": { "comando": { "type": "string", "description": "Frase em português, ex.: 'usa a caixa JBL'." } },
                "required": ["comando"]
            }
        }
    }])
}

/// Corpo do `/v1/chat/completions`. `history` = conversa recente (também a que veio do Gemini).
pub fn request(system: &str, history: &[Turn], max_tokens: u32) -> Value {
    let mut messages = vec![json!({ "role": "system", "content": system })];
    messages.extend(history.iter().map(|t| json!({ "role": t.role, "content": t.content })));
    json!({
        "messages": messages,
        "tools": tools(),
        "max_tokens": max_tokens,
        "temperature": 0.4,
        // Respostas faladas: sem "pensar em voz alta" (mais rápido e sem texto de raciocínio).
        "chat_template_kwargs": { "enable_thinking": false }
    })
}

/// Mensagem com o resultado real da ferramenta, para o modelo responder ao usuário.
pub fn tool_result(id: &str, ok: bool, message: &str) -> Value {
    json!({ "role": "tool", "tool_call_id": id, "content": json!({ "ok": ok, "resultado": message }).to_string() })
}

pub fn parse(body: &str) -> Result<Reply, String> {
    let v: Value = serde_json::from_str(body).map_err(|_| "Resposta ilegível do modelo local.".to_string())?;
    if let Some(e) = v.get("error") {
        return Err(format!("O modelo local falhou: {}", e.get("message").and_then(Value::as_str).unwrap_or("erro")));
    }
    let msg = v.pointer("/choices/0/message").ok_or("Resposta vazia do modelo local.")?;
    if let Some(call) = msg.pointer("/tool_calls/0") {
        let name = call.pointer("/function/name").and_then(Value::as_str).unwrap_or("");
        if name != TOOL_AUDIO {
            return Ok(Reply::Text(format!("Não tenho a ferramenta {name} no modo local.")));
        }
        let args = call.pointer("/function/arguments").and_then(Value::as_str).unwrap_or("{}");
        let comando = serde_json::from_str::<Value>(args)
            .ok()
            .and_then(|a| a.get("comando").and_then(Value::as_str).map(str::to_string))
            .unwrap_or_default();
        let id = call.get("id").and_then(Value::as_str).unwrap_or("local-1").to_string();
        return Ok(Reply::Tool(id, comando));
    }
    let text = msg.get("content").and_then(Value::as_str).unwrap_or("").trim();
    Ok(Reply::Text(strip_markup(text)))
}

/// A resposta vai ser falada: tira marcação Markdown e restos de raciocínio.
pub fn strip_markup(s: &str) -> String {
    let s = match (s.find("<think>"), s.find("</think>")) {
        (Some(_), Some(e)) => &s[e + "</think>".len()..],
        _ => s,
    };
    s.replace("**", "").replace(['*', '#', '`'], "").split_whitespace().collect::<Vec<_>>().join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pedido_tem_sistema_historia_ferramenta_e_sem_raciocinio() {
        let r = request("Você é o JARVIS.", &[Turn { role: "user", content: "oi".into() }], 200);
        assert_eq!(r["messages"][0]["role"], "system");
        assert_eq!(r["messages"][1]["content"], "oi");
        assert_eq!(r["tools"][0]["function"]["name"], TOOL_AUDIO);
        assert!(r["tools"][0]["function"]["description"].as_str().unwrap().contains("português"));
        assert_eq!(r["chat_template_kwargs"]["enable_thinking"], false);
    }

    #[test]
    fn le_texto_e_chamada_de_ferramenta() {
        let t = r#"{"choices":[{"message":{"role":"assistant","content":"O DNS **traduz** nomes."}}]}"#;
        assert_eq!(parse(t).unwrap(), Reply::Text("O DNS traduz nomes.".into()));
        let c = r#"{"choices":[{"message":{"role":"assistant","content":null,"tool_calls":[{"id":"c1","type":"function","function":{"name":"comando_audio","arguments":"{\"comando\":\"volume 40%\"}"}}]}}]}"#;
        assert_eq!(parse(c).unwrap(), Reply::Tool("c1".into(), "volume 40%".into()));
        let other = r#"{"choices":[{"message":{"tool_calls":[{"id":"c2","function":{"name":"apagar_tudo","arguments":"{}"}}]}}]}"#;
        assert!(matches!(parse(other).unwrap(), Reply::Text(t) if t.contains("apagar_tudo")));
        assert!(parse(r#"{"error":{"message":"sem memória"}}"#).unwrap_err().contains("sem memória"));
        assert!(parse("lixo").is_err());
    }

    #[test]
    fn limpa_marcacao_e_raciocinio() {
        assert_eq!(strip_markup("<think>hmm</think>\n## Olá, *Davi*!"), "Olá, Davi!");
    }

    #[test]
    fn resultado_da_ferramenta() {
        let v = tool_result("c1", true, "Volume em 40%.");
        assert_eq!(v["role"], "tool");
        assert!(v["content"].as_str().unwrap().contains("Volume em 40%."));
    }
}
