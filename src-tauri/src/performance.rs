//! Scrape only the owned server's numeric Prometheus counters. Never return
//! labels, raw response text or upstream error bodies to the webview.
use crate::engines::{Metrics, cli};
use serde::Serialize;
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpStream,
    time::{Duration, timeout},
};

#[derive(Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Sample {
    decode: Option<f64>,
    prefill: Option<f64>,
    running: Option<f64>,
    generated: Option<f64>,
    requests: Option<f64>,
    mean_decode: Option<f64>,
    mean_ttft_ms: Option<f64>,
    cache_pct: Option<f64>,
    draft_offered: Option<f64>,
    draft_accepted: Option<f64>,
}

fn parse(body: &str, basalt: bool) -> Option<Sample> {
    let mut out = Sample::default();
    let (mut decode_s, mut prompt, mut hits, mut ttft) = (None, None, None, None);
    for line in body.lines() {
        if line.starts_with('#') {
            continue;
        }
        let Some((key, value)) = line.rsplit_once(' ') else {
            continue;
        };
        let Ok(value) = value.parse::<f64>() else {
            continue;
        };
        if !value.is_finite() || value < 0.0 {
            continue;
        }
        let name = key.split('{').next()?;
        let Some(field) = name.strip_prefix(if basalt { "basalt_" } else { "llamacpp:" }) else {
            continue;
        };
        let number = Some(value);
        match field {
            "requests_running" | "requests_processing" => out.running = number,
            "decode_tokens_per_second" | "predicted_tokens_seconds" => out.decode = number,
            "prefill_tokens_per_second" | "prompt_tokens_seconds" => out.prefill = number,
            "generation_tokens_total" | "tokens_predicted_total" => out.generated = number,
            "decode_seconds_total" | "tokens_predicted_seconds_total" => decode_s = number,
            "draft_tokens_total" if basalt => out.draft_offered = number,
            "draft_tokens_accepted_total" if basalt => out.draft_accepted = number,
            "prompt_tokens_total" => prompt = number,
            "prefix_cache_hit_tokens_total" => hits = number,
            "time_to_first_token_seconds_sum" => ttft = number,
            "time_to_first_token_seconds_count" => out.requests = number,
            _ => {}
        }
    }
    let ratio = |a: Option<f64>, b: Option<f64>, scale: f64| {
        a.zip(b)
            .map(|(x, y)| x / y * scale)
            .filter(|n| n.is_finite())
    };
    out.mean_decode = ratio(out.generated, decode_s, 1.0);
    out.cache_pct = ratio(hits, prompt, 100.0);
    out.mean_ttft_ms = ratio(ttft, out.requests, 1000.0);
    (out.decode.is_some() || out.generated.is_some() || out.prefill.is_some()).then_some(out)
}

pub async fn read(engine: &str) -> Option<Sample> {
    let profile = cli(engine).ok()?.metrics?;
    let request = match profile {
        Metrics::Basalt => "GET /metrics?format=prometheus HTTP/1.0",
        Metrics::LlamaCpp => "GET /metrics HTTP/1.0",
    };
    timeout(Duration::from_millis(1400), async {
        let mut socket = TcpStream::connect("127.0.0.1:8080").await.ok()?;
        let head = format!(
            "{request}\r\nHost: 127.0.0.1:8080\r\nAccept: text/plain\r\nConnection: close\r\n\r\n"
        );
        socket.write_all(head.as_bytes()).await.ok()?;
        let mut bytes = Vec::new();
        socket.take(512 * 1024).read_to_end(&mut bytes).await.ok()?;
        if bytes.len() >= 512 * 1024 {
            return None;
        }
        let (headers, body) = std::str::from_utf8(&bytes).ok()?.split_once("\r\n\r\n")?;
        if headers.split_whitespace().nth(1)? != "200" {
            return None;
        }
        parse(body, matches!(profile, Metrics::Basalt))
    })
    .await
    .ok()
    .flatten()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn draft_counters_distinguish_zero_and_missing() {
        let body = "basalt_generation_tokens_total 100\nbasalt_draft_tokens_total 22\nbasalt_draft_tokens_accepted_total 0";
        let sample = parse(body, true).unwrap();
        assert_eq!(sample.draft_offered, Some(22.0));
        assert_eq!(sample.draft_accepted, Some(0.0));
        assert_eq!(parse("basalt_generation_tokens_total 0", true).unwrap().draft_offered, None);
    }

    #[test]
    fn only_numeric_fields_escape() {
        let sample=parse("basalt_decode_tokens_per_second{model=\"PRIVATE TEXT\"} 213.5\nbasalt_time_to_first_token_seconds_sum 1\nbasalt_time_to_first_token_seconds_count 4\nbasalt_generation_tokens_total 750\nbasalt_decode_seconds_total 3\nbasalt_prompt_tokens_total 100\nbasalt_prefix_cache_hit_tokens_total 75\nbasalt_prefill_tokens_per_second NaN",true).unwrap();
        assert_eq!(sample.mean_ttft_ms, Some(250.0));
        assert_eq!(sample.mean_decode, Some(250.0));
        assert_eq!(sample.cache_pct, Some(75.0));
        assert_eq!(sample.decode, Some(213.5));
        assert_eq!(sample.prefill, None);
        assert!(
            serde_json::to_value(sample)
                .unwrap()
                .as_object()
                .unwrap()
                .values()
                .all(|value| value.is_number() || value.is_null())
        );
        assert!(parse("prompt text 1", true).is_none());
        assert_eq!(
            parse("llamacpp:predicted_tokens_seconds 122", false)
                .unwrap()
                .decode,
            Some(122.0)
        );
    }

    #[test]
    #[ignore = "requires a running local Basalt server"]
    fn live_basalt_metrics() {
        let sample = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap()
            .block_on(read(crate::domain::BASALT))
            .unwrap();
        assert!(sample.decode.is_some() && sample.prefill.is_some());
        assert!(sample.draft_offered.is_some() && sample.draft_accepted.is_some());
    }
}
