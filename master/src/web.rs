//! Web 面板：极简 HTTP/1.1 服务（静态页 + JSON API + SSE），面件由 `include_str!` 嵌入二进制。
//!
//! 可视化部分无鉴权、只读；v0.12.0 新增**本机节点管理**写接口（/api/manage/*）：
//! 仅接受回环对端（127.0.0.1/::1）且必须携带 `X-Starfruit-Admin: 1` 请求头
//! （阻断跨站表单/简单请求伪造），无额外鉴权。

use std::sync::Arc;

use serde_json::Value;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;

use crate::admin::Admin;
use crate::protocol::{now_ms, sniff, Mode, Sniff, State};

const INDEX_HTML: &str = include_str!("../static/index.html");
const STYLE_CSS: &str = include_str!("../static/style.css");
const APP_JS: &str = include_str!("../static/app.js");

// 浏览器图标：透明 PNG 与矢量 logo，随二进制内嵌（零外部文件依赖）。
const LOGO_SVG: &[u8] = include_bytes!("../static/img/logo.svg");
const FAVICON_32: &[u8] = include_bytes!("../static/img/favicon-32.png");
const FAVICON_64: &[u8] = include_bytes!("../static/img/favicon-64.png");
const FAVICON_128: &[u8] = include_bytes!("../static/img/favicon-128.png");
const FAVICON_256: &[u8] = include_bytes!("../static/img/favicon-256.png");
const APPLE_TOUCH_ICON: &[u8] = include_bytes!("../static/img/apple-touch-icon.png");

const BODY_CAP: usize = 64 * 1024;

/// 启动面板监听（TLS 模式复用主节点证书）；监听套接字由调用方绑定（支持端口占用 +1）。
pub async fn serve(
    state: Arc<State>,
    listener: tokio::net::TcpListener,
    addr: String,
    mode: Mode,
    tls: Option<tokio_rustls::TlsAcceptor>,
    admin: Arc<Admin>,
) {
    eprintln!(
        "[web] 面板监听 {}://{}（可视化只读；节点管理仅限本机）",
        if mode == Mode::Tls { "https" } else { "http" },
        addr
    );
    loop {
        match listener.accept().await {
            Ok((stream, _)) => {
                let state = state.clone();
                let tls = tls.clone();
                let admin = admin.clone();
                tokio::spawn(async move {
                    let _ = handle(stream, state, mode, tls, admin).await;
                });
            }
            Err(e) => eprintln!("[web] accept 失败: {e}"),
        }
    }
}

async fn handle(
    raw: TcpStream,
    state: Arc<State>,
    mode: Mode,
    tls: Option<tokio_rustls::TlsAcceptor>,
    admin: Arc<Admin>,
) -> std::io::Result<()> {
    // 管理接口按对端地址拦截：仅回环（127.0.0.1/::1）可写。
    let loopback = raw
        .peer_addr()
        .map(|a| a.ip().is_loopback())
        .unwrap_or(false);

    // 嗅探：加密方式不对 → 明文报错（与 hub 同语义）。
    let mut head = [0u8; 1];
    if raw.peek(&mut head).await? == 0 {
        return Ok(());
    }
    if let Sniff::Reject(msg) = sniff(head[0], mode) {
        let mut raw = raw;
        raw.write_all(msg.as_bytes()).await?;
        raw.write_all(b"\r\n").await?;
        raw.flush().await?;
        return raw.shutdown().await;
    }

    match (mode, tls) {
        (Mode::Tls, Some(acc)) => {
            let stream = acc.accept(raw).await.map_err(|e| {
                std::io::Error::other(format!("TLS 握手失败: {e}"))
            })?;
            handle_http(stream, state, admin, loopback).await
        }
        _ => handle_http(raw, state, admin, loopback).await,
    }
}

async fn handle_http<S>(
    mut stream: S,
    state: Arc<State>,
    admin: Arc<Admin>,
    loopback: bool,
) -> std::io::Result<()>
where
    S: AsyncReadExt + AsyncWriteExt + Unpin,
{
    // 读请求头（上限 16KB）。
    let mut buf = Vec::with_capacity(4096);
    let mut chunk = [0u8; 2048];
    let sep = loop {
        let n = stream.read(&mut chunk).await?;
        if n == 0 {
            return Ok(());
        }
        buf.extend_from_slice(&chunk[..n]);
        if let Some(i) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
            break i;
        }
        if buf.len() > 16 * 1024 {
            return write_resp(&mut stream, 400, "text/plain; charset=utf-8", b"head too large").await;
        }
    };
    let head = String::from_utf8_lossy(&buf[..sep]).to_string();
    let mut body = buf[sep + 4..].to_vec();
    let mut parts = head.split_whitespace();
    let method = parts.next().unwrap_or("").to_string();
    let path = parts.next().unwrap_or("/").to_string();

    // 请求头小写索引（content-length / x-starfruit-admin）。
    let header = |name: &str| -> Option<String> {
        head.lines().skip(1).find_map(|l| {
            let (k, v) = l.split_once(':')?;
            if k.trim().eq_ignore_ascii_case(name) {
                Some(v.trim().to_string())
            } else {
                None
            }
        })
    };

    if method == "POST" {
        let len: usize = header("content-length")
            .and_then(|v| v.parse().ok())
            .unwrap_or(0);
        if len > BODY_CAP {
            return write_resp(&mut stream, 413, "text/plain; charset=utf-8", b"body too large").await;
        }
        while body.len() < len {
            let n = stream.read(&mut chunk).await?;
            if n == 0 {
                break;
            }
            body.extend_from_slice(&chunk[..n]);
        }
        body.truncate(len);
    }

    let (path_only, query) = match path.split_once('?') {
        Some((p, q)) => (p, Some(q)),
        None => (path.as_str(), None),
    };

    // ── 本机节点管理（写 + 含令牌的读）：仅回环对端 + 自定义请求头。──
    if path_only.starts_with("/api/manage/") {
        if !loopback {
            return write_json_err(&mut stream, 403, "节点管理仅限本机（127.0.0.1）访问").await;
        }
        if method == "POST" && header("x-starfruit-admin").as_deref() != Some("1") {
            return write_json_err(&mut stream, 403, "缺少 X-Starfruit-Admin: 1 请求头").await;
        }
        let v: Value = if method == "POST" {
            match serde_json::from_slice(&body) {
                Ok(v) => v,
                Err(e) => {
                    return write_json_err(&mut stream, 400, &format!("JSON 解析失败: {e}")).await;
                }
            }
        } else {
            Value::Null
        };
        let s = |k: &str| v.get(k).and_then(|x| x.as_str()).unwrap_or("").to_string();
        let result: Result<Value, String> = match (method.as_str(), path_only) {
            ("GET", "/api/manage/nodes") => Ok(admin.nodes_json().await),
            ("POST", "/api/manage/add") => admin.add(&s("name"), &s("role"), &s("note")).await,
            ("POST", "/api/manage/update") => {
                admin.update(&s("name"), &s("new_name"), &s("role"), &s("note")).await
            }
            ("POST", "/api/manage/delete") => admin.delete(&s("name")).await,
            ("POST", "/api/manage/token") => admin.reissue(&s("name")).await,
            _ => {
                return write_resp(&mut stream, 405, "text/plain; charset=utf-8", b"method not allowed").await;
            }
        };
        return match result {
            Ok(data) => write_json(&mut stream, &serde_json::json!({ "ok": true, "data": data })).await,
            Err(e) => write_json_err(&mut stream, 400, &e).await,
        };
    }

    if method != "GET" {
        return write_resp(
            &mut stream,
            405,
            "text/plain; charset=utf-8",
            "面板仅支持 GET（管理接口为 POST /api/manage/*）".as_bytes(),
        )
        .await;
    }

    match path_only {
        "/" | "/index.html" => {
            write_resp(&mut stream, 200, "text/html; charset=utf-8", INDEX_HTML.as_bytes()).await
        }
        "/style.css" => {
            write_resp(&mut stream, 200, "text/css; charset=utf-8", STYLE_CSS.as_bytes()).await
        }
        "/app.js" => {
            write_resp(
                &mut stream,
                200,
                "application/javascript; charset=utf-8",
                APP_JS.as_bytes(),
            )
            .await
        }
        // 浏览器图标（/favicon.ico 兼容：直接回 PNG，现代浏览器可正常识别）。
        "/static/img/logo.svg" | "/favicon.svg" => {
            write_resp(&mut stream, 200, "image/svg+xml", LOGO_SVG).await
        }
        "/static/img/favicon-32.png" | "/favicon.ico" => {
            write_resp(&mut stream, 200, "image/png", FAVICON_32).await
        }
        "/static/img/favicon-64.png" => {
            write_resp(&mut stream, 200, "image/png", FAVICON_64).await
        }
        "/static/img/favicon-128.png" => {
            write_resp(&mut stream, 200, "image/png", FAVICON_128).await
        }
        "/static/img/favicon-256.png" => {
            write_resp(&mut stream, 200, "image/png", FAVICON_256).await
        }
        "/static/img/apple-touch-icon.png" => {
            write_resp(&mut stream, 200, "image/png", APPLE_TOUCH_ICON).await
        }
        // 工作团队：加入提示词（代码区展示 + 一键复制），名册变动即时反映。
        "/team" => match admin.view().await {
            Some(t) => {
                write_resp(&mut stream, 200, "text/html; charset=utf-8", t.html.as_bytes()).await
            }
            None => {
                write_resp(
                    &mut stream,
                    404,
                    "text/plain; charset=utf-8",
                    "未配置工作团队（面板「节点管理」添加节点后可用）".as_bytes(),
                )
                .await
            }
        },
        "/team-prompts.md" => match admin.view().await {
            Some(t) => {
                write_resp(&mut stream, 200, "text/markdown; charset=utf-8", t.markdown.as_bytes())
                    .await
            }
            None => write_resp(&mut stream, 404, "text/plain; charset=utf-8", b"no team").await,
        },
        "/api/team" => match admin.view().await {
            Some(t) => write_json(&mut stream, &t.json).await,
            None => write_json(&mut stream, &serde_json::json!({ "team": null })).await,
        },
        "/api/info" => write_json(&mut stream, &admin.info_json()).await,
        "/api/nodes" => {
            let body = nodes_json(&state).await;
            write_json(&mut stream, &body).await
        }
        "/api/messages" => {
            let body = messages_json(&state, query).await;
            write_json(&mut stream, &body).await
        }
        "/api/stats" => {
            let body = stats_json(&state).await;
            write_json(&mut stream, &body).await
        }
        "/events" => sse(stream, state).await,
        _ => write_resp(&mut stream, 404, "text/plain; charset=utf-8", b"not found").await,
    }
}

async fn nodes_json(state: &Arc<State>) -> Value {
    let reg = state.registry.lock().await;
    let backlog = state.backlog.lock().await;
    let mut nodes: Vec<Value> = reg
        .iter()
        .map(|(name, m)| {
            serde_json::json!({
                "name": name,
                "role": m.role,
                "mode": m.mode,
                "enc": m.enc,
                "online": m.online,
                "internal": m.internal,
                "connected_at_ms": m.connected_at_ms,
                "msgs_out": m.msgs_out,
                "msgs_in": m.msgs_in,
                "backlog": backlog.backlog_of(name),
            })
        })
        .collect();
    nodes.sort_by_key(|v| v["name"].as_str().unwrap_or("").to_string());
    serde_json::json!({ "nodes": nodes })
}

async fn messages_json(state: &Arc<State>, query: Option<&str>) -> Value {
    let mut limit: usize = 200;
    let mut before: u64 = u64::MAX;
    if let Some(q) = query {
        for kv in q.split('&') {
            if let Some((k, v)) = kv.split_once('=') {
                match k {
                    "limit" => limit = v.parse().unwrap_or(200).min(1000),
                    "before" => before = v.parse().unwrap_or(u64::MAX),
                    _ => {}
                }
            }
        }
    }
    let hist = state.history.lock().await;
    let msgs: Vec<Value> = hist
        .records
        .iter()
        .filter(|r| r["seq"].as_u64().unwrap_or(0) < before)
        .rev()
        .take(limit)
        .cloned()
        .collect();
    let total = hist.seq;
    serde_json::json!({ "messages": msgs, "total": total })
}

async fn stats_json(state: &Arc<State>) -> Value {
    let reg = state.registry.lock().await;
    let hist = state.history.lock().await;
    let update = state.update.lock().await.clone();
    serde_json::json!({
        "online": reg.values().filter(|m| m.online).count(),
        "registered": reg.len(),
        "total_messages": state.msg_total.load(std::sync::atomic::Ordering::Relaxed),
        "history_size": hist.records.len(),
        "uptime_sec": now_ms().saturating_sub(state.started_at_ms) / 1000,
        "version": crate::update::CURRENT_VERSION,
        "repo_url": crate::update::REPO_URL,
        "update": update,
    })
}

/// SSE：实时推送 message / node_join / node_leave / team_changed 事件。
async fn sse<S>(mut stream: S, state: Arc<State>) -> std::io::Result<()>
where
    S: AsyncReadExt + AsyncWriteExt + Unpin,
{
    let header = concat!(
        "HTTP/1.1 200 OK\r\n",
        "Content-Type: text/event-stream; charset=utf-8\r\n",
        "Cache-Control: no-cache\r\n",
        "Connection: keep-alive\r\n",
        "\r\n",
    );
    stream.write_all(header.as_bytes()).await?;

    let mut rx = state.events.subscribe();
    let mut keepalive = tokio::time::interval(std::time::Duration::from_secs(15));
    loop {
        tokio::select! {
            _ = keepalive.tick() => {
                stream.write_all(b": ping\n\n").await?;
            }
            ev = rx.recv() => {
                match ev {
                    Ok(v) => {
                        let line = format!("data: {v}\n\n");
                        stream.write_all(line.as_bytes()).await?;
                    }
                    // 慢消费者：跳过落后事件继续。
                    Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => continue,
                    Err(_) => break,
                }
            }
        }
    }
    Ok(())
}

async fn write_json<S>(stream: &mut S, body: &Value) -> std::io::Result<()>
where
    S: AsyncReadExt + AsyncWriteExt + Unpin,
{
    write_resp(
        stream,
        200,
        "application/json; charset=utf-8",
        body.to_string().as_bytes(),
    )
    .await
}

async fn write_json_err<S>(stream: &mut S, status: u16, msg: &str) -> std::io::Result<()>
where
    S: AsyncReadExt + AsyncWriteExt + Unpin,
{
    let body = serde_json::json!({ "ok": false, "error": msg });
    write_resp(
        stream,
        status,
        "application/json; charset=utf-8",
        body.to_string().as_bytes(),
    )
    .await
}

async fn write_resp<S>(
    stream: &mut S,
    status: u16,
    ctype: &str,
    body: &[u8],
) -> std::io::Result<()>
where
    S: AsyncReadExt + AsyncWriteExt + Unpin,
{
    let reason = match status {
        200 => "OK",
        400 => "Bad Request",
        403 => "Forbidden",
        404 => "Not Found",
        405 => "Method Not Allowed",
        413 => "Payload Too Large",
        _ => "OK",
    };
    let header = format!(
        "HTTP/1.1 {status} {reason}\r\nContent-Type: {ctype}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        body.len()
    );
    stream.write_all(header.as_bytes()).await?;
    stream.write_all(body).await?;
    stream.flush().await?;
    stream.shutdown().await
}