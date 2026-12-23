//! Lightweight local HTTP Webhook listener for WeCom (企业微信) clock-in automation.
//! Strictly local/LAN only; disabled by default until the user enables it.

use std::collections::HashMap;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream, UdpSocket};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

use serde_json::Value;
use tauri::AppHandle;

use crate::commands::handle_webhook_clock_action;
use crate::domain::models::WebhookSettings;

pub struct WebhookServerHandle {
    stop_flag: Option<Arc<AtomicBool>>,
}

impl Default for WebhookServerHandle {
    fn default() -> Self {
        Self { stop_flag: None }
    }
}

impl WebhookServerHandle {
    pub fn stop(&mut self) {
        if let Some(flag) = self.stop_flag.take() {
            flag.store(true, Ordering::SeqCst);
        }
    }

    pub fn restart(&mut self, app: AppHandle, settings: WebhookSettings) -> Result<(), String> {
        self.stop();
        if !settings.enabled {
            return Ok(());
        }

        let host = if settings.bind_lan {
            "0.0.0.0"
        } else {
            "127.0.0.1"
        };
        let addr = format!("{}:{}", host, settings.port);
        let listener = TcpListener::bind(&addr)
            .map_err(|e| format!("无法监听本地 Webhook 端口 {}：{e}", addr))?;
        listener
            .set_nonblocking(true)
            .map_err(|e| format!("设置非阻塞监听失败：{e}"))?;

        let stop = Arc::new(AtomicBool::new(false));
        let stop_clone = stop.clone();
        self.stop_flag = Some(stop);

        std::thread::spawn(move || {
            while !stop_clone.load(Ordering::SeqCst) {
                match listener.accept() {
                    Ok((stream, _)) => {
                        let _ = stream.set_nonblocking(false);
                        let _ = stream.set_read_timeout(Some(Duration::from_secs(3)));
                        let _ = stream.set_write_timeout(Some(Duration::from_secs(3)));
                        handle_connection(stream, &app);
                    }
                    Err(ref e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                        std::thread::sleep(Duration::from_millis(120));
                    }
                    Err(_) => {
                        std::thread::sleep(Duration::from_millis(300));
                    }
                }
            }
        });

        Ok(())
    }
}

fn handle_connection(mut stream: TcpStream, app: &AppHandle) {
    let mut buf = [0u8; 8192];
    let n = match stream.read(&mut buf) {
        Ok(n) if n > 0 => n,
        _ => return,
    };
    let req = String::from_utf8_lossy(&buf[..n]);
    let mut lines = req.lines();
    let request_line = match lines.next() {
        Some(l) => l,
        None => return,
    };
    let mut parts = request_line.split_whitespace();
    let method = parts.next().unwrap_or("GET");
    let raw_target = parts.next().unwrap_or("/");

    if method == "OPTIONS" {
        write_http_json(&mut stream, 200, r#"{"ok":true}"#);
        return;
    }

    let (path, query_str) = match raw_target.split_once('?') {
        Some((p, q)) => (p, q),
        None => (raw_target, ""),
    };

    if path != "/webhook/wecom" && path != "/clock" && path != "/ping" {
        write_http_json(
            &mut stream,
            404,
            r#"{"ok":false,"message":"未知路径，请使用 /webhook/wecom"}"#,
        );
        return;
    }

    let mut params = parse_query(query_str);
    if let Some((_, body)) = req.split_once("\r\n\r\n") {
        let trimmed = body.trim();
        if !trimmed.is_empty() {
            if let Ok(Value::Object(map)) = serde_json::from_str::<Value>(trimmed) {
                for (k, v) in map {
                    if let Some(s) = v.as_str() {
                        params.insert(k, s.to_string());
                    }
                }
            } else if trimmed.contains('=') {
                for (k, v) in parse_query(trimmed) {
                    params.insert(k, v);
                }
            }
        }
    }

    let token = params.get("token").cloned().unwrap_or_default();
    let action = if path == "/ping" {
        "ping".to_string()
    } else {
        params
            .get("action")
            .cloned()
            .unwrap_or_else(|| "ping".to_string())
    };

    match handle_webhook_clock_action(app, &token, &action, false) {
        Ok(msg) => {
            let body = serde_json::json!({
                "ok": true,
                "action": action,
                "message": msg,
            })
            .to_string();
            write_http_json(&mut stream, 200, &body);
        }
        Err((status, msg)) => {
            let body = serde_json::json!({
                "ok": false,
                "message": msg,
            })
            .to_string();
            write_http_json(&mut stream, status, &body);
        }
    }
}

fn parse_query(q: &str) -> HashMap<String, String> {
    let mut map = HashMap::new();
    for pair in q.split('&') {
        if pair.is_empty() {
            continue;
        }
        if let Some((k, v)) = pair.split_once('=') {
            map.insert(url_decode(k), url_decode(v));
        }
    }
    map
}

fn url_decode(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let bytes = s.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'+' {
            out.push(' ');
            i += 1;
        } else if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let Ok(hex) = std::str::from_utf8(&bytes[i + 1..i + 3]) {
                if let Ok(b) = u8::from_str_radix(hex, 16) {
                    out.push(b as char);
                    i += 3;
                    continue;
                }
            }
            out.push(bytes[i] as char);
            i += 1;
        } else {
            out.push(bytes[i] as char);
            i += 1;
        }
    }
    out
}

fn write_http_json(stream: &mut TcpStream, status: u16, json: &str) {
    let reason = match status {
        200 => "OK",
        400 => "Bad Request",
        401 => "Unauthorized",
        404 => "Not Found",
        _ => "Internal Server Error",
    };
    let resp = format!(
        "HTTP/1.1 {status} {reason}\r\nContent-Type: application/json; charset=utf-8\r\nAccess-Control-Allow-Origin: *\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{json}",
        json.len()
    );
    let _ = stream.write_all(resp.as_bytes());
    let _ = stream.flush();
}

/// Detect the primary LAN IPv4 address via OS routing table (no packets sent).
pub fn detect_local_ipv4() -> String {
    if let Ok(socket) = UdpSocket::bind("0.0.0.0:0") {
        if socket.connect("8.8.8.8:80").is_ok() {
            if let Ok(addr) = socket.local_addr() {
                return addr.ip().to_string();
            }
        }
    }
    "127.0.0.1".to_string()
}
