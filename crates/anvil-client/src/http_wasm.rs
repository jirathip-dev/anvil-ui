//! Browser `fetch` + `EventSource` transport for [`crate::AnvilClient`] on
//! `wasm32-unknown-unknown`.

use serde::de::DeserializeOwned;
use tokio::sync::{mpsc, oneshot, watch};
use wasm_bindgen::closure::Closure;
use wasm_bindgen::{JsCast, JsValue};
use wasm_bindgen_futures::JsFuture;
use web_sys::{
    AbortController, AbortSignal, EventSource, Headers, MessageEvent, ReadableStreamDefaultReader,
    Request, RequestInit, RequestMode, Response, Url, Window,
};

use crate::error::ClientError;
use crate::http::{
    API_PREFIX, AnvilClient, BoundedBodyBuf, CappedErrorBuf, HttpMethod, REFUSAL_BODY_CAP,
    REFUSAL_READ_BUDGET_MS, await_before_deadline, http_error_from_body, is_cancelled,
    timeout_error, wait_for_cancel,
};
use crate::sse::{ConnectionState, ReconnectBackoff, StreamUpdate};

/// RAII timeout guard for a single browser `fetch` request + response body read.
///
/// Wires an [`AbortController`] signal into `RequestInit` and schedules a single `window.setTimeout`
/// deadline. When the deadline fires, it calls `controller.abort()` (cancelling both in-flight
/// fetch headers and active `ReadableStream` body reads) and flips the `watch` channel so awaited
/// futures wake immediately. Dropping the guard clears the timer and aborts any unfinished fetch.
struct FetchDeadline {
    window: Window,
    controller: AbortController,
    timeout_ms: u64,
    timer_handle: Option<i32>,
    _timer_cb: Option<Closure<dyn FnMut()>>,
    expired_rx: watch::Receiver<bool>,
    completed: bool,
}

impl FetchDeadline {
    fn start(window: Window, timeout_ms: u64) -> Result<Self, ClientError> {
        let controller = AbortController::new().map_err(|e| js_local_error(&e))?;
        let (tx, expired_rx) = watch::channel(false);
        let ctrl_for_cb = controller.clone();
        let cb = Closure::once(move || {
            ctrl_for_cb.abort();
            let _prev = tx.send_replace(true);
        });
        let delay_i32 = i32::try_from(timeout_ms).unwrap_or(i32::MAX);
        let timer_handle = window
            .set_timeout_with_callback_and_timeout_and_arguments_0(
                cb.as_ref().unchecked_ref(),
                delay_i32,
            )
            .ok();
        Ok(Self {
            window,
            controller,
            timeout_ms,
            timer_handle,
            _timer_cb: Some(cb),
            expired_rx,
            completed: false,
        })
    }

    fn signal(&self) -> AbortSignal {
        self.controller.signal()
    }

    fn is_expired(&mut self) -> bool {
        is_cancelled(&mut self.expired_rx)
    }

    fn mark_completed(&mut self) {
        self.completed = true;
    }

    fn abort(&self) {
        self.controller.abort();
    }

    async fn race<T>(
        &mut self,
        fut: impl std::future::Future<Output = T>,
    ) -> Result<T, ClientError> {
        await_before_deadline(&mut self.expired_rx, self.timeout_ms, fut).await
    }
}

impl Drop for FetchDeadline {
    fn drop(&mut self) {
        if let Some(handle) = self.timer_handle.take() {
            self.window.clear_timeout_with_handle(handle);
        }
        if !self.completed {
            self.controller.abort();
        }
    }
}

pub(crate) fn validate_base_url(raw: &str) -> Result<String, ClientError> {
    let trimmed = raw.trim();
    let bad = || ClientError::BadUrl {
        url: raw.to_owned(),
    };
    let parsed = Url::new(trimmed).map_err(|_| bad())?;
    let protocol = parsed.protocol();
    let has_forbidden = !parsed.search().is_empty()
        || !parsed.hash().is_empty()
        || !parsed.username().is_empty()
        || !parsed.password().is_empty();
    if !matches!(protocol.as_str(), "http:" | "https:") || parsed.host().is_empty() || has_forbidden
    {
        return Err(bad());
    }
    Ok(trimmed.trim_end_matches('/').to_owned())
}

pub(crate) async fn execute_json<T: DeserializeOwned>(
    client: &AnvilClient,
    method: HttpMethod,
    path: &str,
    body: Option<Vec<u8>>,
) -> Result<T, ClientError> {
    let window = web_sys::window().ok_or_else(|| ClientError::Local {
        message: "browser Window is unavailable".into(),
    })?;
    let timeout_ms = client.timeout_ms();
    let mut deadline = FetchDeadline::start(window.clone(), timeout_ms)?;
    let signal = deadline.signal();
    let request = build_fetch_request(client, method, path, body, &signal)?;
    let resp_value = deadline
        .race(JsFuture::from(window.fetch_with_request(&request)))
        .await?
        .map_err(|err| {
            if deadline.is_expired() {
                timeout_error(timeout_ms)
            } else {
                js_network_error(&window, &err)
            }
        })?;
    let response: Response = resp_value.dyn_into().map_err(|e| js_local_error(&e))?;
    let status = response.status();

    if !(200..300).contains(&status) {
        let buf = read_error_stream(&window, &response, REFUSAL_BODY_CAP, &mut deadline).await;
        deadline.mark_completed();
        return Err(http_error_from_body(status, &buf));
    }

    let max_bytes = client.max_body_bytes();
    if declared_content_length(&response).is_some_and(|declared| declared > max_bytes) {
        cancel_response_body(&response);
        deadline.abort();
        deadline.mark_completed();
        return Err(ClientError::Decode {
            message: format!("response body exceeds {max_bytes} byte limit"),
        });
    }

    let bytes = read_bounded_stream(&window, &response, max_bytes, &mut deadline).await?;
    deadline.mark_completed();
    serde_json::from_slice(&bytes).map_err(|e| ClientError::Decode {
        message: format!("invalid JSON response: {e}"),
    })
}

fn build_fetch_request(
    client: &AnvilClient,
    method: HttpMethod,
    path: &str,
    body: Option<Vec<u8>>,
    signal: &AbortSignal,
) -> Result<Request, ClientError> {
    let init = RequestInit::new();
    init.set_method(method.as_str());
    init.set_mode(RequestMode::Cors);
    init.set_signal(Some(signal));

    let headers = Headers::new().map_err(|e| js_local_error(&e))?;
    headers
        .set("Accept", "application/json")
        .map_err(|e| js_local_error(&e))?;
    if let Some(token) = client.token() {
        headers
            .set("Authorization", &format!("Bearer {token}"))
            .map_err(|e| js_local_error(&e))?;
    }
    if let Some(bytes) = body {
        headers
            .set("Content-Type", "application/json")
            .map_err(|e| js_local_error(&e))?;
        let array = js_sys::Uint8Array::from(bytes.as_slice());
        init.set_body(&array.into());
    }
    init.set_headers(&headers);

    let url = format!("{}{API_PREFIX}{path}", client.base_url());
    Request::new_with_str_and_init(&url, &init).map_err(|e| js_local_error(&e))
}

fn declared_content_length(response: &Response) -> Option<usize> {
    response
        .headers()
        .get("content-length")
        .ok()
        .flatten()
        .and_then(|raw| raw.trim().parse::<usize>().ok())
}

fn cancel_response_body(response: &Response) {
    if let Some(stream) = response.body() {
        drop(stream.cancel());
    }
}

fn body_reader(response: &Response) -> Result<Option<ReadableStreamDefaultReader>, ClientError> {
    let Some(stream) = response.body() else {
        return Ok(None);
    };
    let reader = stream
        .get_reader()
        .dyn_into::<ReadableStreamDefaultReader>()
        .map_err(|e| js_local_error(&e))?;
    Ok(Some(reader))
}

async fn next_stream_chunk(
    reader: &ReadableStreamDefaultReader,
) -> Result<Option<js_sys::Uint8Array>, JsValue> {
    let result = JsFuture::from(reader.read()).await?;
    let done = js_sys::Reflect::get(&result, &JsValue::from_str("done"))?
        .as_bool()
        .unwrap_or(false);
    if done {
        return Ok(None);
    }
    let val = js_sys::Reflect::get(&result, &JsValue::from_str("value"))?;
    if val.is_undefined() || val.is_null() {
        return Ok(Some(js_sys::Uint8Array::new_with_length(0)));
    }
    let array = val
        .dyn_into::<js_sys::Uint8Array>()
        .map_err(|_| JsValue::from_str("stream chunk is not a Uint8Array"))?;
    Ok(Some(array))
}

fn cancel_reader(reader: &ReadableStreamDefaultReader) {
    drop(reader.cancel());
    reader.release_lock();
}

async fn read_bounded_stream(
    window: &Window,
    response: &Response,
    max_bytes: usize,
    deadline: &mut FetchDeadline,
) -> Result<Vec<u8>, ClientError> {
    let Some(reader) = body_reader(response)? else {
        return Ok(Vec::new());
    };
    let mut acc = BoundedBodyBuf::new(max_bytes);
    loop {
        let chunk = match deadline.race(next_stream_chunk(&reader)).await {
            Ok(Ok(Some(c))) => c,
            Ok(Ok(None)) => {
                reader.release_lock();
                return Ok(acc.into_vec());
            }
            Ok(Err(err)) => {
                cancel_reader(&reader);
                return Err(if deadline.is_expired() {
                    timeout_error(deadline.timeout_ms)
                } else {
                    js_network_error(window, &err)
                });
            }
            Err(timeout_err) => {
                cancel_reader(&reader);
                return Err(timeout_err);
            }
        };
        let Ok(len) = usize::try_from(chunk.length()) else {
            cancel_reader(&reader);
            return Err(ClientError::Decode {
                message: "response chunk length exceeds platform pointer size".into(),
            });
        };
        if len == 0 {
            continue;
        }
        match acc.alloc_tail(len) {
            Ok(dest) => chunk.copy_to(dest),
            Err(err) => {
                cancel_reader(&reader);
                return Err(err);
            }
        }
    }
}

async fn read_error_stream(
    window: &Window,
    response: &Response,
    max_bytes: usize,
    deadline: &mut FetchDeadline,
) -> Vec<u8> {
    let Ok(Some(reader)) = body_reader(response) else {
        return Vec::new();
    };
    let mut refusal_cap = FetchDeadline::start(window.clone(), REFUSAL_READ_BUDGET_MS).ok();
    let mut acc = CappedErrorBuf::new(max_bytes);
    loop {
        let next = match refusal_cap.as_mut() {
            Some(cap) => deadline.race(cap.race(next_stream_chunk(&reader))).await,
            None => deadline.race(next_stream_chunk(&reader)).await.map(Ok),
        };
        let Ok(Ok(Ok(Some(chunk)))) = next else {
            cancel_reader(&reader);
            if let Some(cap) = refusal_cap.as_mut() {
                cap.mark_completed();
            }
            return acc.into_vec();
        };
        let len = usize::try_from(chunk.length()).unwrap_or(usize::MAX);
        if let Some(dest) = acc.alloc_capped_tail(len) {
            let take_u32 = u32::try_from(dest.len()).unwrap_or(u32::MAX);
            chunk.subarray(0, take_u32).copy_to(dest);
        }
        if acc.is_full() {
            cancel_reader(&reader);
            if let Some(cap) = refusal_cap.as_mut() {
                cap.mark_completed();
            }
            return acc.into_vec();
        }
    }
}

enum StreamMsg {
    State(ConnectionState),
    Update(StreamUpdate),
    Closed,
}

enum AttemptOutcome {
    Cancelled,
    Closed { was_live: bool },
}

pub(crate) async fn run_stream(
    client: &AnvilClient,
    mut cancel: watch::Receiver<bool>,
    mut on_state: impl FnMut(ConnectionState),
    mut on_update: impl FnMut(StreamUpdate),
) -> Result<(), ClientError> {
    let mut current: Option<ConnectionState> = None;
    let mut emit_state = |next: ConnectionState| {
        if current != Some(next) {
            current = Some(next);
            on_state(next);
        }
    };

    if is_cancelled(&mut cancel) {
        emit_state(ConnectionState::Off);
        return Ok(());
    }

    let url = format!("{}{API_PREFIX}/stream", client.base_url());
    let mut backoff = ReconnectBackoff::new(client.retry_base_ms(), client.retry_max_ms());

    loop {
        if is_cancelled(&mut cancel) {
            emit_state(ConnectionState::Off);
            return Ok(());
        }
        emit_state(ConnectionState::Reconnecting);
        match stream_once_wasm(&url, &mut cancel, &mut emit_state, &mut on_update).await? {
            AttemptOutcome::Cancelled => {
                emit_state(ConnectionState::Off);
                return Ok(());
            }
            AttemptOutcome::Closed { was_live } => {
                if was_live {
                    backoff.reset();
                }
                emit_state(ConnectionState::Offline);
                let delay_ms = backoff.next_delay_ms();
                if !sleep_ms_or_cancel(delay_ms, &mut cancel).await {
                    emit_state(ConnectionState::Off);
                    return Ok(());
                }
            }
        }
    }
}

async fn stream_once_wasm(
    url: &str,
    cancel: &mut watch::Receiver<bool>,
    emit_state: &mut impl FnMut(ConnectionState),
    on_update: &mut impl FnMut(StreamUpdate),
) -> Result<AttemptOutcome, ClientError> {
    let es = EventSource::new(url).map_err(|e| js_local_error(&e))?;
    let (tx, mut rx) = mpsc::unbounded_channel::<StreamMsg>();

    let tx_open = tx.clone();
    let on_open = Closure::<dyn FnMut()>::new(move || {
        drop(tx_open.send(StreamMsg::State(ConnectionState::Live)));
    });
    es.set_onopen(Some(on_open.as_ref().unchecked_ref()));

    let tx_err = tx.clone();
    let es_err = es.clone();
    let on_error = Closure::<dyn FnMut()>::new(move || {
        if es_err.ready_state() == EventSource::CLOSED {
            drop(tx_err.send(StreamMsg::Closed));
        } else {
            let offline = web_sys::window().is_some_and(|w| !w.navigator().on_line());
            let next = if offline {
                ConnectionState::Offline
            } else {
                ConnectionState::Reconnecting
            };
            drop(tx_err.send(StreamMsg::State(next)));
        }
    });
    es.set_onerror(Some(on_error.as_ref().unchecked_ref()));

    let on_msg = Closure::<dyn FnMut(MessageEvent)>::new(move |ev: MessageEvent| {
        drop(tx.send(StreamMsg::State(ConnectionState::Live)));
        let data = ev.data().as_string().unwrap_or_default();
        let update = if data == "init" {
            StreamUpdate::Init
        } else {
            StreamUpdate::Tick
        };
        drop(tx.send(StreamMsg::Update(update)));
    });
    es.add_event_listener_with_callback("update", on_msg.as_ref().unchecked_ref())
        .map_err(|e| js_local_error(&e))?;

    let mut was_live = false;
    let outcome = loop {
        tokio::select! {
            biased;
            () = wait_for_cancel(cancel) => break AttemptOutcome::Cancelled,
            msg = rx.recv() => {
                let Some(msg) = msg else { break AttemptOutcome::Closed { was_live }; };
                match msg {
                    StreamMsg::State(next) => {
                        if next == ConnectionState::Live {
                            was_live = true;
                        }
                        emit_state(next);
                    }
                    StreamMsg::Update(update) => {
                        was_live = true;
                        on_update(update);
                    }
                    StreamMsg::Closed => break AttemptOutcome::Closed { was_live },
                }
            }
        }
    };

    es.set_onopen(None);
    es.set_onerror(None);
    drop(es.remove_event_listener_with_callback("update", on_msg.as_ref().unchecked_ref()));
    es.close();
    drop(on_open);
    drop(on_error);
    drop(on_msg);
    Ok(outcome)
}

async fn sleep_ms_or_cancel(delay_ms: u64, cancel: &mut watch::Receiver<bool>) -> bool {
    let Some(window) = web_sys::window() else {
        return false;
    };
    let delay_i32 = i32::try_from(delay_ms).unwrap_or(i32::MAX);
    let (tx, rx) = oneshot::channel::<()>();
    let cb = Closure::once(move || {
        tx.send(()).unwrap_or(());
    });
    let Ok(handle) = window.set_timeout_with_callback_and_timeout_and_arguments_0(
        cb.as_ref().unchecked_ref(),
        delay_i32,
    ) else {
        return false;
    };
    let completed = tokio::select! {
        biased;
        () = wait_for_cancel(cancel) => {
            window.clear_timeout_with_handle(handle);
            false
        }
        _ = rx => true,
    };
    drop(cb);
    completed
}

fn js_error_string(err: &JsValue) -> String {
    err.as_string().unwrap_or_else(|| format!("{err:?}"))
}

fn js_local_error(err: &JsValue) -> ClientError {
    ClientError::Local {
        message: js_error_string(err),
    }
}

fn js_network_error(window: &Window, err: &JsValue) -> ClientError {
    ClientError::Network {
        message: js_error_string(err),
        offline: !window.navigator().on_line(),
    }
}
