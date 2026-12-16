//! 串流 provider 共用流程:一邊送音訊一邊收結果,音訊結束後等伺服器吐完剩下的 final。

use std::time::Duration;

use anyhow::{Context, Result, bail};
use futures_util::{SinkExt, StreamExt};
use tokio::net::TcpStream;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::http::HeaderValue;
use tokio_tungstenite::tungstenite::{Bytes, Message, Utf8Bytes};
use tokio_tungstenite::{MaybeTlsStream, WebSocketStream};

use super::AudioRx;

pub type Ws = WebSocketStream<MaybeTlsStream<TcpStream>>;

/// 收到最後一則結果後,最多再等伺服器多久。
const DRAIN_TIMEOUT: Duration = Duration::from_secs(3);

pub enum Flow {
    Continue,
    /// 伺服器已把結果送完,可以關連線。
    Done,
}

pub async fn connect(url: &str, headers: &[(&'static str, String)]) -> Result<Ws> {
    let mut req = url.into_client_request()?;
    for (k, v) in headers {
        req.headers_mut().insert(*k, HeaderValue::from_str(v)?);
    }
    let (ws, _) = tokio_tungstenite::connect_async(req).await.context("連不上辨識服務")?;
    Ok(ws)
}

pub async fn run(
    ws: Ws,
    mut audio: AudioRx,
    end_of_stream: String,
    mut on_text: impl FnMut(&str) -> Result<Flow> + Send,
) -> Result<()> {
    let (mut tx, mut rx) = ws.split();

    // 第一階段:送音訊同時收字幕
    loop {
        tokio::select! {
            chunk = audio.recv() => match chunk {
                Some(pcm) => tx.send(Message::Binary(Bytes::from(pcm))).await.context("送出音訊失敗")?,
                None => {
                    tx.send(Message::Text(Utf8Bytes::from(end_of_stream))).await.ok();
                    break;
                }
            },
            msg = rx.next() => match msg {
                Some(Ok(Message::Text(t))) => {
                    if let Flow::Done = on_text(t.as_str())? {
                        bail!("辨識服務提前結束了這段辨識");
                    }
                }
                Some(Ok(Message::Close(frame))) => {
                    let reason = frame.map(|f| f.reason.to_string()).unwrap_or_default();
                    bail!("辨識服務提前關閉了連線 {reason}");
                }
                Some(Ok(_)) => {}
                Some(Err(e)) => return Err(e).context("辨識服務連線中斷"),
                None => bail!("辨識服務提前關閉了連線"),
            },
        }
    }

    // 第二階段:收尾。出錯就用目前已有的文字,不要讓使用者整段白講
    let drain = async {
        while let Some(Ok(msg)) = rx.next().await {
            if let Message::Text(t) = msg {
                match on_text(t.as_str()) {
                    Ok(Flow::Continue) => {}
                    Ok(Flow::Done) | Err(_) => break,
                }
            }
        }
    };
    let _ = tokio::time::timeout(DRAIN_TIMEOUT, drain).await;

    // 結果收齊才會關連線,不值得讓使用者等伺服器回 close frame
    let _ = tokio::time::timeout(Duration::from_millis(200), tx.close()).await;
    Ok(())
}
