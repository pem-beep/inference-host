//! Readiness never generates text or follows an engine redirect.
use reqwest::{Client, redirect::Policy};
use serde::Deserialize;
use std::{sync::OnceLock, time::Duration};

const MODELS: &str = "http://127.0.0.1:8080/v1/models";
const MAX_BODY: usize = 64 * 1024;

#[derive(Deserialize)]
struct Models {
    data: Vec<Model>,
}

#[derive(Deserialize)]
struct Model {
    id: String,
}

async fn fetch(url: &str) -> Option<Models> {
    static CLIENT: OnceLock<Option<Client>> = OnceLock::new();
    let client = CLIENT
        .get_or_init(|| {
            Client::builder()
                .no_proxy()
                .redirect(Policy::none())
                .timeout(Duration::from_secs(2))
                .pool_max_idle_per_host(0)
                .build()
                .ok()
        })
        .as_ref()?;
    let mut response = client.get(url).send().await.ok()?;
    if !response.status().is_success() {
        return None;
    }
    let mut body = Vec::new();
    while let Some(chunk) = response.chunk().await.ok()? {
        if body.len() + chunk.len() > MAX_BODY {
            return None;
        }
        body.extend_from_slice(&chunk);
    }
    let mut models: Models = serde_json::from_slice(&body).ok()?;
    models.data.retain(|m| !m.id.trim().is_empty());
    (!models.data.is_empty()).then_some(models)
}

pub(super) async fn external_model() -> Option<String> {
    fetch(MODELS).await?.data.into_iter().next().map(|m| m.id)
}

#[derive(Debug, PartialEq)]
pub(super) enum Ready {
    Matched,
    // Some custom definitions let the server choose its own ID. Never write
    // the preset alias to client files unless the server actually lists it.
    ServerAssigned,
}

pub(super) async fn check(backend: &str, id: &str) -> Result<Ready, &'static str> {
    probe(MODELS, id, crate::engines::sets_model_id(backend)).await
}

async fn probe(url: &str, id: &str, bound: bool) -> Result<Ready, &'static str> {
    let models = fetch(url)
        .await
        .ok_or("waiting for /v1/models to list a model")?;
    if models.data.iter().any(|m| m.id == id) {
        Ok(Ready::Matched)
    } else if bound {
        Err("the server did not list the requested model ID")
    } else {
        Ok(Ready::ServerAssigned)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::{
        io::{AsyncBufReadExt, AsyncWriteExt, BufReader},
        net::TcpListener,
    };

    #[test]
    fn loading_or_wrong_models_do_not_confirm_a_launch() {
        tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap().block_on(async {
            let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
            let url = format!("http://{}/v1/models", listener.local_addr().unwrap());
            let server = tokio::spawn(async move {
                for (status, body) in [
                    (503, r#"{"data":[{"id":"wanted"}]}"#),
                    (200, r#"{"data":[]}"#),
                    (200, r#"{"data":[{"id":"other"}]}"#),
                    (200, r#"{"data":[{"id":"other"},{"id":"wanted"}]}"#),
                    (200, r#"{"data":[{"id":"auto"}]}"#),
                ] {
                    let (mut stream, _) = listener.accept().await.unwrap();
                    let mut headers = BufReader::new(&mut stream).lines();
                    assert_eq!(headers.next_line().await.unwrap().unwrap(), "GET /v1/models HTTP/1.1");
                    while let Some(line) = headers.next_line().await.unwrap() {
                        if line.is_empty() { break; }
                    }
                    let reply = format!("HTTP/1.1 {status} Test\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len());
                    stream.write_all(reply.as_bytes()).await.unwrap();
                }
            });
            for _ in 0..3 {
                assert!(probe(&url, "wanted", true).await.is_err());
            }
            assert_eq!(probe(&url, "wanted", true).await, Ok(Ready::Matched));
            assert_eq!(probe(&url, "wanted", false).await, Ok(Ready::ServerAssigned));
            server.await.unwrap();
        });
    }
}
