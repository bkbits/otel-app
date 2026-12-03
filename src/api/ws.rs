use std::time::Duration;

use axum::extract::State;
use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::response::Response;
use tokio::sync::broadcast::error::RecvError;

use crate::state::{AppState, WsEvent};

const PING_INTERVAL: Duration = Duration::from_secs(30);

/// `GET /api/ws`：登录后订阅新数据推送（cookie 认证由 SaTokenLayer 完成）。
pub async fn ws_handler(ws: WebSocketUpgrade, State(state): State<AppState>) -> Response {
    ws.on_upgrade(move |socket| handle_socket(socket, state))
}

async fn handle_socket(mut socket: WebSocket, state: AppState) {
    let mut events = state.events.subscribe();
    let mut ping = tokio::time::interval(PING_INTERVAL);
    ping.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    ping.tick().await;

    loop {
        tokio::select! {
            event = events.recv() => match event {
                Ok(event) => {
                    let Ok(payload) = serde_json::to_string(&event) else {
                        continue;
                    };
                    if socket.send(Message::Text(payload.into())).await.is_err() {
                        break;
                    }
                }
                // 客户端过慢导致积压：跳过丢失的消息，保持连接
                Err(RecvError::Lagged(skipped)) => {
                    tracing::debug!(skipped, "WebSocket 客户端处理过慢，跳过部分推送");
                }
                Err(RecvError::Closed) => break,
            },
            _ = ping.tick() => {
                let Ok(payload) = serde_json::to_string(&WsEvent::Ping) else {
                    continue;
                };
                if socket.send(Message::Text(payload.into())).await.is_err() {
                    break;
                }
            }
            incoming = socket.recv() => match incoming {
                Some(Ok(Message::Close(_))) | None | Some(Err(_)) => break,
                // 客户端消息目前无处理需求
                Some(Ok(_)) => {}
            },
        }
    }

    tracing::debug!("WebSocket 连接关闭");
}
