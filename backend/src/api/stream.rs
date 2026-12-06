use std::{convert::Infallible, time::Duration};

use axum::{
    extract::State,
    http::{HeaderName, HeaderValue, header},
    response::{
        IntoResponse,
        sse::{Event, KeepAlive, Sse},
    },
};
use futures_util::{Stream, StreamExt, stream};
use serde::Serialize;
use tokio_stream::wrappers::{BroadcastStream, errors::BroadcastStreamRecvError};

use crate::{mqtt::LiveState, state::AppState};

#[derive(Serialize, utoipa::ToSchema)]
#[schema(as = LiveEvent)]
struct LiveEventJson<'a> {
    #[serde(rename = "type")]
    kind: &'static str,
    car_id: i64,
    state: &'a LiveState,
}

fn event(state: &LiveState) -> Option<Event> {
    let data = serde_json::to_string(&LiveEventJson { kind: "state", car_id: state.car_id, state }).ok()?;
    Some(Event::default().event("state").data(data))
}

/// `event: state` with a full `LiveEvent` snapshot; initial snapshots for all
/// known cars are sent on connect. Keep-alive comments every 15 s (Cloudflare
/// ends idle responses after ~100–125 s).
///
/// Proxy-friendly: `Cache-Control: no-cache` and `X-Accel-Buffering: no` stop
/// intermediaries (nginx-style proxies, Cloudflare) from buffering, and the
/// compression layer skips `text/event-stream`.
#[utoipa::path(
    get,
    path = "/api/v1/stream",
    tag = "stream",
    responses((status = 200, description = "Server-sent events: `event: state` with a `LiveEvent` JSON body", content_type = "text/event-stream", body = LiveEventJson<'static>))
)]
pub async fn stream(State(st): State<AppState>) -> impl IntoResponse {
    (
        [
            (header::CACHE_CONTROL, HeaderValue::from_static("no-cache")),
            (HeaderName::from_static("x-accel-buffering"), HeaderValue::from_static("no")),
        ],
        sse(st).await,
    )
}

async fn sse(st: AppState) -> Sse<impl Stream<Item = Result<Event, Infallible>>> {
    let rx = st.live.tx.subscribe();
    // Counted while the response stream is alive (the mirror's live poller speeds up).
    let client = st.live.stream_client();
    let initial: Vec<Event> = st.live.snapshot().await.iter().filter_map(event).collect();
    let live = BroadcastStream::new(rx).filter_map(|m| async move {
        match m {
            Ok(ev) => event(&ev.state),
            Err(BroadcastStreamRecvError::Lagged(_)) => None,
        }
    });
    let s = stream::iter(initial).chain(live).map(move |e| {
        let _alive = &client;
        Ok(e)
    });
    Sse::new(s).keep_alive(KeepAlive::new().interval(Duration::from_secs(15)).text("keep-alive"))
}
