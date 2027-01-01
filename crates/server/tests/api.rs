//! Prove dell'API locale su una cartella dati temporanea, senza modelli.

use std::sync::Arc;

use app_core::Core;
use app_core::instance::{self, InstanceKind};
use serde_json::{Value, json};

const TOKEN: &str = "token-di-prova";

struct Fixture {
    dir: std::path::PathBuf,
    base: String,
    http: reqwest::Client,
    api: Option<app_server::ApiHandle>,
}

impl Fixture {
    async fn new(name: &str, kind: InstanceKind) -> Self {
        let dir = std::env::temp_dir().join(format!("api-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let core = Arc::new(Core::new(&dir).unwrap());
        let api = app_server::start_with_token(core, &dir, kind, 0, TOKEN.into())
            .await
            .unwrap();
        Self {
            base: format!("http://127.0.0.1:{}", api.port()),
            http: reqwest::Client::builder().no_proxy().build().unwrap(),
            api: Some(api),
            dir,
        }
    }

    fn get(&self, path: &str) -> reqwest::RequestBuilder {
        self.http
            .get(format!("{}{path}", self.base))
            .bearer_auth(TOKEN)
    }

    fn post(&self, path: &str) -> reqwest::RequestBuilder {
        self.http
            .post(format!("{}{path}", self.base))
            .bearer_auth(TOKEN)
    }

    async fn close(mut self) {
        if let Some(api) = self.api.take() {
            api.stop().await;
        }
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

#[tokio::test]
async fn il_token_e_obbligatorio() {
    let f = Fixture::new("token", InstanceKind::App).await;

    let none = f
        .http
        .get(format!("{}/api/info", f.base))
        .send()
        .await
        .unwrap();
    assert_eq!(none.status(), 401);
    let body: Value = none.json().await.unwrap();
    assert_eq!(body["error"]["type"], "authentication_error");

    let wrong = f
        .http
        .get(format!("{}/api/info", f.base))
        .bearer_auth("altro")
        .send()
        .await
        .unwrap();
    assert_eq!(wrong.status(), 401);

    // Anche gli indirizzi sconosciuti chiedono il token: non rivelano nulla.
    let unknown = f
        .http
        .get(format!("{}/segreto", f.base))
        .send()
        .await
        .unwrap();
    assert_eq!(unknown.status(), 401);

    let ok = f.get("/api/info").send().await.unwrap();
    assert_eq!(ok.status(), 200);
    let info: Value = ok.json().await.unwrap();
    assert_eq!(info["kind"], "app");
    f.close().await;
}

#[tokio::test]
async fn le_pagine_web_sono_respinte() {
    let f = Fixture::new("origin", InstanceKind::App).await;
    // Una pagina web che conoscesse il token resta comunque fuori.
    let from_page = f
        .get("/api/info")
        .header("Origin", "https://esempio.com")
        .send()
        .await
        .unwrap();
    assert_eq!(from_page.status(), 403);

    // DNS rebinding: un nome che punta a 127.0.0.1 ma non è "localhost".
    let rebinding = f
        .get("/api/info")
        .header("Host", "attacco.esempio.com")
        .send()
        .await
        .unwrap();
    assert_eq!(rebinding.status(), 403);
    f.close().await;
}

#[tokio::test]
async fn file_di_blocco_e_chiusura() {
    let f = Fixture::new("lock", InstanceKind::Server).await;
    let lock = instance::read_lock(&f.dir).expect("file di blocco scritto");
    assert_eq!(lock.token, TOKEN);
    assert_eq!(lock.kind, InstanceKind::Server);
    assert_eq!(format!("http://127.0.0.1:{}", lock.port), f.base);

    let shutdown = f.post("/api/shutdown").send().await.unwrap();
    assert_eq!(shutdown.status(), 202);
    let api = f.api.as_ref().unwrap();
    tokio::time::timeout(std::time::Duration::from_secs(2), api.quit_requested())
        .await
        .expect("chiusura segnalata");

    let dir = f.dir.clone();
    f.close().await;
    assert!(instance::read_lock(&dir).is_none(), "file di blocco tolto");
}

#[tokio::test]
async fn l_app_non_si_chiude_da_fuori() {
    let f = Fixture::new("app-shutdown", InstanceKind::App).await;
    let shutdown = f.post("/api/shutdown").send().await.unwrap();
    assert_eq!(shutdown.status(), 409);
    f.close().await;
}

#[tokio::test]
async fn conversazioni() {
    let f = Fixture::new("conv", InstanceKind::App).await;
    let created: Value = f
        .post("/api/conversations")
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let id = created["id"].as_i64().unwrap();

    let renamed = f
        .http
        .patch(format!("{}/api/conversations/{id}", f.base))
        .bearer_auth(TOKEN)
        .json(&json!({ "title": "Da VS Code" }))
        .send()
        .await
        .unwrap();
    assert_eq!(renamed.status(), 204);

    let list: Value = f
        .get("/api/conversations")
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(list[0]["title"], "Da VS Code");

    let messages: Value = f
        .get(&format!("/api/conversations/{id}/messages"))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(messages, json!([]));

    // Senza un modello caricato l'errore arriva subito, non a flusso aperto.
    let send = f
        .post(&format!("/api/conversations/{id}/messages"))
        .json(&json!({ "text": "Ciao", "model": { "kind": "local" } }))
        .send()
        .await
        .unwrap();
    assert_eq!(send.status(), 400);
    let body: Value = send.json().await.unwrap();
    assert!(
        body["error"]["message"]
            .as_str()
            .unwrap()
            .contains("Nessun modello locale")
    );
    f.close().await;
}

#[tokio::test]
async fn endpoint_compatibile_openai() {
    let f = Fixture::new("openai", InstanceKind::App).await;
    let models: Value = f
        .get("/v1/models")
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(models["object"], "list");
    assert_eq!(models["data"], json!([]));

    let unknown = f
        .post("/v1/chat/completions")
        .json(&json!({ "model": "gpt-4o", "messages": [{ "role": "user", "content": "Ciao" }] }))
        .send()
        .await
        .unwrap();
    assert_eq!(unknown.status(), 404);

    let no_model = f
        .post("/v1/chat/completions")
        .json(&json!({ "model": "local", "stream": true, "messages": [{ "role": "user", "content": "Ciao" }] }))
        .send()
        .await
        .unwrap();
    assert_eq!(no_model.status(), 400);
    f.close().await;
}

#[tokio::test]
async fn un_corpo_illeggibile_risponde_in_json() {
    let f = Fixture::new("malformed", InstanceKind::App).await;
    let reply = f
        .post("/v1/chat/completions")
        .header("content-type", "application/json")
        .body("{ non è json")
        .send()
        .await
        .unwrap();
    assert_eq!(reply.status(), 400);
    let body: Value = reply.json().await.unwrap();
    assert_eq!(body["error"]["type"], "invalid_request_error");
    assert!(
        body["error"]["message"]
            .as_str()
            .is_some_and(|m| !m.is_empty())
    );
    f.close().await;
}

#[tokio::test]
async fn endpoint_immagini_openai_solo_locali() {
    let f = Fixture::new("images", InstanceKind::App).await;

    // Elenco modelli locali pronti (inizialmente vuoto).
    let list: Value = f
        .get("/api/media/models")
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(list, json!([]));

    // Prompt vuoto -> 400.
    let empty = f
        .post("/v1/images/generations")
        .json(&json!({ "prompt": "   " }))
        .send()
        .await
        .unwrap();
    assert_eq!(empty.status(), 400);

    // response_format diverso da b64_json -> 400.
    let url_fmt = f
        .post("/v1/images/generations")
        .json(&json!({ "prompt": "un pino", "response_format": "url" }))
        .send()
        .await
        .unwrap();
    assert_eq!(url_fmt.status(), 400);

    // Modelli cloud sempre rifiutati dall'API locale -> 403 (ADR 0040).
    for cloud_model in ["gpt-image-1", "dall-e-3", "openai/gpt-image-1"] {
        let res = f
            .post("/v1/images/generations")
            .json(&json!({ "prompt": "un pino", "model": cloud_model }))
            .send()
            .await
            .unwrap();
        assert_eq!(res.status(), 403, "modello cloud {cloud_model}");
        let body: Value = res.json().await.unwrap();
        assert_eq!(body["error"]["type"], "permission_error");
    }

    // Modello sconosciuto -> 404.
    let unknown = f
        .post("/v1/images/generations")
        .json(&json!({ "prompt": "un pino", "model": "modello-che-non-esiste" }))
        .send()
        .await
        .unwrap();
    assert_eq!(unknown.status(), 404);

    // `auto` senza motore installato -> 400 con messaggio chiaro.
    let no_engine = f
        .post("/v1/images/generations")
        .json(&json!({ "prompt": "un pino", "model": "auto", "size": "512x512", "n": 1 }))
        .send()
        .await
        .unwrap();
    assert_eq!(no_engine.status(), 400);
    let body: Value = no_engine.json().await.unwrap();
    assert!(
        body["error"]["message"]
            .as_str()
            .unwrap()
            .contains("stable-diffusion.cpp")
    );

    // `/v1/images/edits` multipart: rifiuta i modelli cloud con 403 e gestisce la mancanza di motore.
    let mut mp = Vec::new();
    mp.extend_from_slice(
        b"--testb\r\nContent-Disposition: form-data; name=\"prompt\"\r\n\r\nnotturno\r\n",
    );
    mp.extend_from_slice(
        b"--testb\r\nContent-Disposition: form-data; name=\"model\"\r\n\r\ngpt-image-1\r\n",
    );
    mp.extend_from_slice(
        b"--testb\r\nContent-Disposition: form-data; name=\"image\"; filename=\"a.png\"\r\nContent-Type: image/png\r\n\r\n\x89PNG\r\n\x1a\n1234\r\n--testb--\r\n",
    );
    let edit_cloud = f
        .post("/v1/images/edits")
        .header("content-type", "multipart/form-data; boundary=testb")
        .body(mp)
        .send()
        .await
        .unwrap();
    assert_eq!(edit_cloud.status(), 403);

    // Content-Type non ammesso -> 415.
    let bad_ct = f
        .post("/v1/images/edits")
        .header("content-type", "text/plain")
        .body("ciao")
        .send()
        .await
        .unwrap();
    assert_eq!(bad_ct.status(), 415);

    f.close().await;
}
