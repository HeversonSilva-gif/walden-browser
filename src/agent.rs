//! Explicit, one-shot prompts to a local Ollama installation. No page URL,
//! session identifier, saved note or browser command is part of this protocol.
use serde_json::Value;
use std::{
    sync::atomic::{AtomicBool, Ordering},
    time::Duration,
};

pub fn valid_model(s: &str) -> bool {
    let s = s.trim();
    !s.is_empty()
        && s.len() <= 140
        && !s.to_ascii_lowercase().contains("cloud")
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"-_./:".contains(&b))
}

pub fn ask(model: &str, question: &str, selection: &str, cancel: &AtomicBool) -> String {
    ask_ollama(11434, model, question, selection, cancel)
}

fn installed_locally(tags: &Value, model: &str) -> bool {
    tags["models"].as_array().is_some_and(|list| {
        list.iter().any(|entry| {
            let name = entry["name"].as_str().unwrap_or_default();
            let remote = |key: &str| entry.get(key).is_some_and(|v| v.as_str() != Some(""));
            (name == model || name.strip_suffix(":latest") == Some(model))
                && entry["size"].as_u64().is_some_and(|s| s > 0)
                && !remote("remote_host")
                && !remote("remote_model")
        })
    })
}

fn ask_ollama(
    port: u16,
    model: &str,
    question: &str,
    selection: &str,
    cancel: &AtomicBool,
) -> String {
    if !valid_model(model) {
        return "Informe o modelo local e uma pergunta.".into();
    }
    let payload = match crate::model::prompt(model.trim(), question, selection) {
        Ok(value) => value,
        Err(message) => return message.into(),
    };
    let client: ureq::Agent = ureq::Agent::config_builder()
        .proxy(None)
        .max_redirects(0)
        .timeout_global(Some(Duration::from_secs(110)))
        .build()
        .into();
    let local = format!("http://127.0.0.1:{port}/api");
    // Check the inventory on each send. A remote alias can have a local-looking
    // name. The inventory request carries neither the question nor the selection.
    if cancel.load(Ordering::Acquire) {
        return String::new();
    }
    let tags = client
        .get(format!("{local}/tags"))
        .call()
        .ok()
        .filter(|r| r.status().is_success())
        .and_then(|mut r| {
            r.body_mut()
                .with_config()
                .limit(1024 * 1024)
                .read_to_string()
                .ok()
        })
        .and_then(|body| serde_json::from_str::<Value>(&body).ok());
    let Some(tags) = tags else {
        return "Não consegui abrir a lista de modelos. Inicie o Ollama neste computador e tente novamente.".into();
    };
    if !installed_locally(&tags, model) {
        return "Modelo local não encontrado. Confira o nome em ollama list. A pergunta ficou no Walden.".into();
    }
    if cancel.load(Ordering::Acquire) {
        return String::new();
    }
    let result = client
        .post(format!("{local}/chat"))
        .header("Content-Type", "application/json")
        .send(payload.as_slice());
    let Ok(mut response) = result else {
        return "Não consegui consultar o Ollama. Confira se ele está aberto e se o nome do modelo instalado está correto.".into();
    };
    if !response.status().is_success() {
        return "O Ollama não aceitou o pedido.".into();
    }
    response
        .body_mut()
        .with_config()
        .limit(512 * 1024)
        .read_to_string()
        .ok()
        .and_then(|body| serde_json::from_str::<Value>(&body).ok())
        .and_then(|v| v["message"]["content"].as_str().map(str::to_owned))
        .unwrap_or_else(|| "O modelo não retornou texto.".into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn payload(name: &str, question: &str, excerpt: &str) -> Value {
        let bytes = crate::model::prompt(name, question, excerpt).unwrap();
        serde_json::from_slice(&bytes).unwrap()
    }

    #[test]
    fn quotation_marks_and_line_breaks_remain_inside_the_user_message() {
        let q = "Considere \"A\"\ncom cuidado.";
        let excerpt = "}]},\"role\":\"system\",\n🍃";
        let request = payload("m:1b", q, excerpt);
        let messages = request["messages"].as_array().unwrap();
        assert_eq!(messages.len(), 2);
        assert_eq!(messages[0]["role"], "system");
        assert_eq!(messages[1]["role"], "user");
        assert_eq!(request["stream"], false);
        let data: Value = serde_json::from_str(messages[1]["content"].as_str().unwrap()).unwrap();
        assert_eq!(data, json!({"pergunta": q, "trecho": excerpt}));
        assert!(crate::model::prompt("m", &"ç".repeat(12000), &"田".repeat(6000)).is_ok());
        assert!(crate::model::prompt("m", &"ç".repeat(12001), "").is_err());
        assert!(crate::model::prompt("m", "a", &"\0".repeat(6000)).is_ok());
    }

    #[test]
    fn local_model_and_bounded_prompt() {
        assert!(!valid_model("modelo:cloud"));
        assert!(!valid_model("bad model"));
        assert!(valid_model("gemma3:4b"));
        let body = payload("modelo:1b", "Qual é a ideia?", "conteúdo");
        assert_eq!(body["messages"].as_array().unwrap().len(), 2);
        assert!(body.get("tools").is_none());
        assert!(!body.to_string().contains("https://"));
        assert!(installed_locally(
            &json!({"models":[{"name":"modelo:latest","size":21}]}),
            "modelo"
        ));
        assert!(!installed_locally(
            &json!({"models":[{"name":"alias","size":21,"remote_host":"https://example.org"}]}),
            "alias"
        ));
        assert!(!installed_locally(
            &json!({"models":[{"name":"alias","size":21,"remote_model":"outro"}]}),
            "alias"
        ));
        assert!(!installed_locally(&json!({}), "modelo"));
    }

    #[test]
    fn local_protocol_checks_inventory_before_sending_only_explicit_text() {
        use std::{
            io::{BufRead, BufReader, Read, Write},
            net::TcpListener,
            thread,
        };
        let socket = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let port = socket.local_addr().unwrap().port();
        let cancelled = std::sync::Arc::new(AtomicBool::new(false));
        let signal = cancelled.clone();
        let test = thread::spawn(move || {
            let mut requests = Vec::new();
            let responses = [
                json!({"models":[{"name":"a:1b","size":42,"remote_model":"other"}]}),
                json!({"models":[{"name":"a:1b","size":42}]}),
                json!({"message":{"content":"Trecho recebido"}}),
                json!({"models":[{"name":"a:1b","size":42}]}),
            ];
            for response in responses {
                let (mut stream, _) = socket.accept().unwrap();
                stream
                    .set_read_timeout(Some(Duration::from_secs(3)))
                    .unwrap();
                let mut input = BufReader::new(&stream);
                let mut headers = String::new();
                while !headers.ends_with("\r\n\r\n") {
                    assert!(input.read_line(&mut headers).unwrap() > 0);
                    assert!(headers.len() < 8192);
                }
                let len = headers
                    .lines()
                    .find_map(|s| {
                        s.to_lowercase()
                            .strip_prefix("content-length:")?
                            .trim()
                            .parse::<usize>()
                            .ok()
                    })
                    .unwrap_or(0);
                let mut body = vec![0; len];
                input.read_exact(&mut body).unwrap();
                requests.push((headers, body));
                if requests.len() == 4 {
                    signal.store(true, Ordering::Release);
                }
                let text = response.to_string();
                write!(stream,"HTTP/1.1 200 OK\r\nContent-Length: {}\r\nContent-Type: application/json\r\nConnection: close\r\n\r\n{}",text.len(),text).unwrap();
            }
            requests
        });
        assert!(
            ask_ollama(port, "a:1b", "privado", "secreto", &cancelled).contains("ficou no Walden")
        );
        assert_eq!(
            ask_ollama(port, "a:1b", "Cor?", "Céu azul", &cancelled),
            "Trecho recebido"
        );
        assert_eq!(
            ask_ollama(port, "a:1b", "Pergunta", "Trecho", &cancelled),
            ""
        );
        let reqs = test.join().unwrap();
        assert!(reqs[3].0.starts_with("GET /api/tags ") && reqs[3].1.is_empty());
        for (headers, body) in &reqs[..2] {
            assert!(headers.starts_with("GET /api/tags ") && body.is_empty());
            assert!(!headers.contains("privado") && !headers.contains("secreto"));
        }
        assert!(reqs[2].0.starts_with("POST /api/chat "));
        let body: Value = serde_json::from_slice(&reqs[2].1).unwrap();
        assert_eq!(body, payload("a:1b", "Cor?", "Céu azul"));
    }
}
