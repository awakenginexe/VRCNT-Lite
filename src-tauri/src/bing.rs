//! Microphone speech recognition over Microsoft Edge's speech service, the same unofficial
//! stream Kikitan and VRCNT use. Lite captures the mic itself, sends 16 kHz mono PCM, and reads
//! partial (`speech.hypothesis`) and final (`speech.phrase`) results.
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::Sample;
use futures_util::{SinkExt, StreamExt};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tauri::State;
use tokio::sync::{oneshot, watch, Notify};
use tokio_tungstenite::tungstenite::{client::IntoClientRequest, Message};

const ENDPOINT: &str = "wss://speech.platform.bing.com/speech/recognition/edge/interactive/v1";
const TRUSTED_CLIENT_TOKEN: &str = "6A5AA1D4EAFF4E9FB37E23D68491D6F4";
const SEC_MS_GEC_VERSION: &str = "1-145.0.3800.70";
const SAMPLE_RATE: u32 = 16_000;
/// 100 ms of 16 kHz mono audio per message.
const CHUNK_SAMPLES: usize = 1_600;
/// About 6 s of audio survives a reconnect; older audio is dropped first.
const MAX_QUEUED_CHUNKS: usize = 64;
/// Reconnect with fresh ids after this many phrases, as VRCNT does.
const MAX_TURNS: u32 = 20;
const MAX_EVENTS: usize = 128;
const MAX_FAILED_CONNECTS: u32 = 5;

// ---------- Protocol ----------

/// The Edge client's rolling access value: SHA-256 of Windows file-time ticks rounded down to
/// 30 seconds, followed by the trusted client token.
fn sec_ms_gec(unix_seconds: u64) -> String {
    let ticks = (unix_seconds + 11_644_473_600) * 10_000_000;
    let rounded = ticks - ticks % 300_000_000;
    let digest = Sha256::digest(format!("{rounded}{TRUSTED_CLIENT_TOKEN}").as_bytes());
    digest.iter().map(|byte| format!("{byte:02X}")).collect()
}

fn websocket_url(locale: &str, gec: &str) -> String {
    format!(
        "{ENDPOINT}?TrustedClientToken={TRUSTED_CLIENT_TOKEN}&Sec-MS-GEC={gec}&Sec-MS-GEC-Version={SEC_MS_GEC_VERSION}&language={locale}&profanity=raw"
    )
}

/// `YYYY-MM-DDTHH:MM:SSZ` in UTC, via Howard Hinnant's days-to-civil algorithm.
fn timestamp(unix_seconds: u64) -> String {
    let days = (unix_seconds / 86_400) as i64;
    let seconds = unix_seconds % 86_400;
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    format!(
        "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}Z",
        seconds / 3_600,
        seconds % 3_600 / 60,
        seconds % 60
    )
}

fn now_unix() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_secs())
}

fn text_message(
    path: &str,
    body: &Value,
    request_id: Option<&str>,
    content_type: Option<&str>,
    at: &str,
) -> String {
    let mut headers = vec![format!("X-Timestamp:{at}"), format!("Path:{path}")];
    if let Some(id) = request_id {
        headers.push(format!("X-RequestId:{id}"));
    }
    if let Some(kind) = content_type {
        headers.push(format!("Content-Type:{kind}"));
    }
    format!("{}\r\n\r\n{body}", headers.join("\r\n"))
}

fn binary_message(
    path: &str,
    body: &[u8],
    request_id: &str,
    stream_id: &str,
    content_type: Option<&str>,
    at: &str,
) -> Vec<u8> {
    let mut headers = vec![
        format!("X-Timestamp:{at}"),
        format!("Path:{path}"),
        format!("X-RequestId:{request_id}"),
    ];
    if let Some(kind) = content_type {
        headers.push(format!("Content-Type:{kind}"));
    }
    headers.push(format!("X-StreamId:{stream_id}"));
    let headers = headers.join("\r\n");
    let mut message = Vec::with_capacity(2 + headers.len() + body.len());
    // Headers are a few dozen bytes, far below the u16 length prefix.
    message.extend_from_slice(&(headers.len() as u16).to_be_bytes());
    message.extend_from_slice(headers.as_bytes());
    message.extend_from_slice(body);
    message
}

/// The 44-byte streaming WAV header (sizes left at zero) that opens each audio request.
fn wav_header(sample_rate: u32) -> [u8; 44] {
    let mut header = [0u8; 44];
    header[0..4].copy_from_slice(b"RIFF");
    header[8..12].copy_from_slice(b"WAVE");
    header[12..16].copy_from_slice(b"fmt ");
    header[16..20].copy_from_slice(&16u32.to_le_bytes());
    header[20..22].copy_from_slice(&1u16.to_le_bytes());
    header[22..24].copy_from_slice(&1u16.to_le_bytes());
    header[24..28].copy_from_slice(&sample_rate.to_le_bytes());
    header[28..32].copy_from_slice(&(sample_rate * 2).to_le_bytes());
    header[32..34].copy_from_slice(&2u16.to_le_bytes());
    header[34..36].copy_from_slice(&16u16.to_le_bytes());
    header[36..40].copy_from_slice(b"data");
    header
}

#[derive(Debug, PartialEq)]
enum ServerEvent {
    TurnStart(Option<String>),
    TurnEnd,
    Hypothesis(String),
    Phrase(String),
}

fn server_event(headers: &str, body: &[u8]) -> Option<ServerEvent> {
    let path = headers
        .split("\r\n")
        .find_map(|line| {
            line.split_once(':')
                .filter(|(key, _)| key.trim().eq_ignore_ascii_case("path"))
        })
        .map(|(_, value)| value.trim().to_ascii_lowercase())?;
    let payload: Value = serde_json::from_slice(body).unwrap_or(Value::Null);
    let text = |key: &str| payload[key].as_str().unwrap_or("").trim().to_string();
    match path.as_str() {
        "turn.start" => Some(ServerEvent::TurnStart(
            payload["context"]["serviceTag"]
                .as_str()
                .map(str::to_string),
        )),
        "turn.end" => Some(ServerEvent::TurnEnd),
        "speech.hypothesis" => Some(ServerEvent::Hypothesis(text("Text"))),
        "speech.phrase" => Some(ServerEvent::Phrase(text("DisplayText"))),
        _ => None,
    }
}

fn parse_text(message: &str) -> Option<ServerEvent> {
    let (headers, body) = message.split_once("\r\n\r\n").unwrap_or((message, ""));
    server_event(headers, body.as_bytes())
}

fn parse_binary(message: &[u8]) -> Option<ServerEvent> {
    let length = usize::from(u16::from_be_bytes([*message.first()?, *message.get(1)?]));
    let headers = message.get(2..2 + length)?;
    server_event(&String::from_utf8_lossy(headers), &message[2 + length..])
}

// ---------- Audio ----------

/// Area-averaging resampler to 16 kHz: each output sample is the mean of the input samples it
/// covers, which also low-passes speech enough for recognition.
struct Downsampler {
    step: f64,
    consumed: f64,
    next_edge: f64,
    sum: f32,
    count: u32,
    last: f32,
    ready: Vec<i16>,
}

impl Downsampler {
    fn new(input_rate: u32) -> Self {
        let step = f64::from(input_rate) / f64::from(SAMPLE_RATE);
        Self {
            step,
            consumed: 0.0,
            next_edge: step,
            sum: 0.0,
            count: 0,
            last: 0.0,
            ready: Vec::new(),
        }
    }

    fn push(&mut self, sample: f32) {
        self.sum += sample;
        self.count += 1;
        self.consumed += 1.0;
        while self.consumed >= self.next_edge {
            if self.count > 0 {
                self.last = self.sum / self.count as f32;
                self.sum = 0.0;
                self.count = 0;
            }
            self.ready
                .push((self.last.clamp(-1.0, 1.0) * f32::from(i16::MAX)) as i16);
            self.next_edge += self.step;
        }
    }

    /// Whole 100 ms chunks as little-endian PCM bytes.
    fn take_chunks(&mut self) -> Vec<Vec<u8>> {
        let whole = self.ready.len() / CHUNK_SAMPLES * CHUNK_SAMPLES;
        self.ready
            .drain(..whole)
            .collect::<Vec<_>>()
            .chunks(CHUNK_SAMPLES)
            .map(|chunk| {
                chunk
                    .iter()
                    .flat_map(|sample| sample.to_le_bytes())
                    .collect()
            })
            .collect()
    }
}

#[derive(Default)]
struct AudioQueue {
    chunks: Mutex<VecDeque<Vec<u8>>>,
    ready: Notify,
}

impl AudioQueue {
    fn push(&self, chunk: Vec<u8>) {
        let mut chunks = self.chunks.lock().unwrap();
        if chunks.len() >= MAX_QUEUED_CHUNKS {
            chunks.pop_front();
        }
        chunks.push_back(chunk);
        drop(chunks);
        self.ready.notify_one();
    }

    fn take(&self) -> Vec<Vec<u8>> {
        self.chunks.lock().unwrap().drain(..).collect()
    }
}

fn microphone_name(device: &cpal::Device) -> Option<String> {
    device
        .description()
        .ok()
        .map(|description| description.name().to_string())
}

#[tauri::command]
pub fn list_microphones() -> Result<Vec<String>, String> {
    let devices = cpal::default_host()
        .input_devices()
        .map_err(|error| format!("Windows could not list microphones: {error}"))?;
    let mut names: Vec<String> = Vec::new();
    for name in devices.filter_map(|device| microphone_name(&device)) {
        if !names.contains(&name) {
            names.push(name);
        }
    }
    Ok(names)
}

fn build_capture(
    microphone: Option<&str>,
    audio: Arc<AudioQueue>,
    events: Events,
) -> Result<cpal::Stream, String> {
    let host = cpal::default_host();
    let device = match microphone {
        Some(wanted) => host
            .input_devices()
            .map_err(|error| format!("Windows could not list microphones: {error}"))?
            .find(|device| microphone_name(device).as_deref() == Some(wanted))
            .ok_or_else(|| {
                format!("Microphone \"{wanted}\" is not connected. Choose another microphone.")
            })?,
        None => host.default_input_device().ok_or(
            "Windows has no default microphone. Plug one in or choose one in the mic menu.",
        )?,
    };
    let supported = device
        .default_input_config()
        .map_err(|error| format!("The microphone could not be opened: {error}"))?;
    let config = supported.config();
    let channels = usize::from(config.channels.max(1));
    let mut downsampler = Downsampler::new(config.sample_rate);
    let on_error = move |error: cpal::Error| {
        if matches!(error.kind(), cpal::ErrorKind::DeviceNotAvailable) {
            events.push(SpeechEvent::error("The microphone was disconnected."));
        }
    };
    macro_rules! capture {
        ($sample:ty) => {
            device.build_input_stream::<$sample, _, _>(
                config,
                move |data: &[$sample], _| {
                    for frame in data.chunks(channels) {
                        let mono = frame
                            .iter()
                            .map(|sample| sample.to_sample::<f32>())
                            .sum::<f32>()
                            / frame.len() as f32;
                        downsampler.push(mono);
                    }
                    for chunk in downsampler.take_chunks() {
                        audio.push(chunk);
                    }
                },
                on_error,
                None,
            )
        };
    }
    let stream = match supported.sample_format() {
        cpal::SampleFormat::F32 => capture!(f32),
        cpal::SampleFormat::I16 => capture!(i16),
        cpal::SampleFormat::I32 => capture!(i32),
        cpal::SampleFormat::U16 => capture!(u16),
        cpal::SampleFormat::U8 => capture!(u8),
        cpal::SampleFormat::I8 => capture!(i8),
        other => {
            return Err(format!(
                "The microphone uses an unsupported sample format ({other:?})."
            ))
        }
    }
    .map_err(|error| format!("The microphone could not be opened: {error}"))?;
    stream
        .play()
        .map_err(|error| format!("The microphone could not start: {error}"))?;
    Ok(stream)
}

/// The capture stream cannot leave its thread, so it lives on one that waits for the session to end.
async fn start_capture(
    microphone: Option<String>,
    audio: Arc<AudioQueue>,
    events: Events,
) -> Result<std::sync::mpsc::Sender<()>, String> {
    let (started, started_rx) = oneshot::channel();
    let (stop, stop_rx) = std::sync::mpsc::channel::<()>();
    std::thread::spawn(
        move || match build_capture(microphone.as_deref(), audio, events) {
            Ok(stream) => {
                let _ = started.send(Ok(()));
                // Returns when the session drops `stop`.
                let _ = stop_rx.recv();
                drop(stream);
            }
            Err(error) => {
                let _ = started.send(Err(error));
            }
        },
    );
    started_rx
        .await
        .map_err(|_| "The microphone thread stopped unexpectedly.".to_string())??;
    Ok(stop)
}

// ---------- Session ----------

#[derive(Debug, Clone, Deserialize, Serialize, PartialEq)]
#[serde(rename_all = "lowercase")]
enum EventKind {
    Ready,
    Partial,
    Final,
    Error,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct SpeechEvent {
    kind: EventKind,
    text: String,
}

impl SpeechEvent {
    fn new(kind: EventKind, text: impl Into<String>) -> Self {
        Self {
            kind,
            text: text.into(),
        }
    }

    fn error(text: impl Into<String>) -> Self {
        Self::new(EventKind::Error, text)
    }
}

#[derive(Clone, Default)]
struct Events(Arc<Mutex<VecDeque<SpeechEvent>>>);

impl Events {
    fn push(&self, event: SpeechEvent) {
        let mut events = self.0.lock().unwrap();
        if events.len() >= MAX_EVENTS {
            let partial = events.iter().position(|old| old.kind == EventKind::Partial);
            events.remove(partial.unwrap_or(0));
        }
        events.push_back(event);
    }

    fn drain(&self) -> Vec<SpeechEvent> {
        self.0.lock().unwrap().drain(..).collect()
    }
}

struct Session {
    events: Events,
    // Dropping these ends the capture thread and the connection task.
    _stop_capture: std::sync::mpsc::Sender<()>,
    _stop_connection: watch::Sender<()>,
}

#[derive(Default)]
pub struct SpeechState {
    sessions: Mutex<HashMap<u32, Session>>,
}

fn new_id() -> String {
    uuid::Uuid::new_v4().simple().to_string()
}

/// One connection: config, then audio until it closes. `connected` reports whether it got that far.
async fn stream_once(
    locale: &str,
    audio: &AudioQueue,
    events: &Events,
    connected: &mut bool,
) -> Result<(), String> {
    let mut request = websocket_url(locale, &sec_ms_gec(now_unix()))
        .into_client_request()
        .map_err(|error| error.to_string())?;
    request
        .headers_mut()
        .insert("Origin", "https://www.bing.com".parse().unwrap());
    request
        .headers_mut()
        .insert("X-ConnectionId", new_id().parse().unwrap());
    let (socket, _) = tokio::time::timeout(
        Duration::from_secs(10),
        tokio_tungstenite::connect_async(request),
    )
    .await
    .map_err(|_| "Microsoft speech did not answer in time.".to_string())?
    .map_err(|error| format!("Microsoft speech refused the connection: {error}"))?;
    let (mut sender, mut receiver) = socket.split();
    *connected = true;

    let mut request_id = new_id();
    let mut bytes_sent: u64 = 0;
    let mut turns = 0;
    let mut service_tag: Option<String> = None;
    let mut recent_finals: VecDeque<(String, String)> = VecDeque::new();
    let config = json!({"context": {
        "audio": {"source": {"bitspersample": "16", "channelcount": "1", "model": "", "samplerate": SAMPLE_RATE.to_string(), "type": "Stream"}},
        "os": {"name": "Client", "platform": "Windows", "version": "10"},
        "system": {"build": "Windows-x64", "name": "SpeechSDK", "version": "1.15.0"}
    }});
    let at = timestamp(now_unix());
    sender
        .send(Message::text(text_message(
            "speech.config",
            &config,
            None,
            Some("application/json"),
            &at,
        )))
        .await
        .map_err(|e| e.to_string())?;
    sender
        .send(Message::text(text_message(
            "speech.context",
            &json!({"audio": {"streams": {"1": null}}}),
            Some(&request_id),
            None,
            &at,
        )))
        .await
        .map_err(|e| e.to_string())?;
    sender
        .send(Message::binary(binary_message(
            "audio",
            &wav_header(SAMPLE_RATE),
            &request_id,
            "1",
            Some("audio/x-wav"),
            &at,
        )))
        .await
        .map_err(|e| e.to_string())?;

    loop {
        tokio::select! {
            _ = audio.ready.notified() => {
                for chunk in audio.take() {
                    let message = binary_message("audio", &chunk, &request_id, "1", None, &timestamp(now_unix()));
                    sender.send(Message::binary(message)).await.map_err(|e| e.to_string())?;
                    bytes_sent += chunk.len() as u64;
                }
            }
            incoming = receiver.next() => {
                let event = match incoming {
                    None | Some(Ok(Message::Close(_))) => return Ok(()),
                    Some(Err(error)) => return Err(error.to_string()),
                    Some(Ok(Message::Text(text))) => parse_text(text.as_str()),
                    Some(Ok(Message::Binary(bytes))) => parse_binary(&bytes),
                    Some(Ok(_)) => None,
                };
                match event {
                    Some(ServerEvent::TurnStart(tag)) => service_tag = tag,
                    Some(ServerEvent::Hypothesis(text)) if !text.is_empty() => events.push(SpeechEvent::new(EventKind::Partial, text)),
                    Some(ServerEvent::Phrase(text)) if !text.is_empty() => {
                        let key = (request_id.clone(), text.clone());
                        if !recent_finals.contains(&key) {
                            if recent_finals.len() >= 64 { recent_finals.pop_front(); }
                            recent_finals.push_back(key);
                            events.push(SpeechEvent::new(EventKind::Final, text));
                        }
                    }
                    Some(ServerEvent::TurnEnd) => {
                        turns += 1;
                        if turns >= MAX_TURNS {
                            return Ok(());
                        }
                        // Continue the same audio stream from where the last phrase ended.
                        request_id = new_id();
                        let offset = bytes_sent * 10_000_000 / u64::from(SAMPLE_RATE * 2);
                        let context = json!({
                            "audio": {"streams": {"1": null}},
                            "continuation": {"audio": {"streams": {"1": {"offset": offset.to_string()}}}, "previousServiceTag": service_tag}
                        });
                        let at = timestamp(now_unix());
                        sender.send(Message::text(text_message("speech.context", &context, Some(&request_id), Some("application/json"), &at))).await.map_err(|e| e.to_string())?;
                        sender.send(Message::binary(binary_message("audio", &wav_header(SAMPLE_RATE), &request_id, "1", Some("audio/x-wav"), &at))).await.map_err(|e| e.to_string())?;
                    }
                    _ => {}
                }
            }
        }
    }
}

/// Keeps a connection open for the session, reconnecting after drops; queued audio is kept.
async fn run_connection(
    locale: String,
    audio: Arc<AudioQueue>,
    events: Events,
    mut stop: watch::Receiver<()>,
) {
    let mut failures = 0;
    loop {
        let mut connected = false;
        let outcome = tokio::select! {
            outcome = stream_once(&locale, &audio, &events, &mut connected) => outcome,
            _ = stop.changed() => return,
        };
        if connected {
            failures = 0;
        } else {
            failures += 1;
        }
        if let Err(error) = outcome {
            if failures >= MAX_FAILED_CONNECTS {
                events.push(SpeechEvent::error(format!(
                    "Bing speech could not connect. Check your internet connection. ({error})"
                )));
                return;
            }
        }
        tokio::select! {
            _ = tokio::time::sleep(Duration::from_millis(500)) => {}
            _ = stop.changed() => return,
        }
    }
}

fn valid_locale(locale: &str) -> bool {
    !locale.is_empty()
        && locale.len() <= 35
        && locale
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || c == b'-')
}

fn valid_microphone(name: &str) -> bool {
    !name.is_empty() && name.chars().count() <= 256 && !name.chars().any(char::is_control)
}

#[tauri::command]
pub async fn open_bing(
    state: State<'_, SpeechState>,
    session: u32,
    locale: String,
    microphone: Option<String>,
) -> Result<(), String> {
    if !valid_locale(&locale) {
        return Err("Invalid spoken language.".into());
    }
    if microphone
        .as_deref()
        .is_some_and(|name| !valid_microphone(name))
    {
        return Err("Invalid microphone name.".into());
    }
    let audio = Arc::new(AudioQueue::default());
    let events = Events::default();
    let stop_capture = start_capture(microphone, audio.clone(), events.clone()).await?;
    let (stop_connection, stop) = watch::channel(());
    // `ready` is reported once the capture runs; the first phrase waits for the connection anyway.
    events.push(SpeechEvent::new(EventKind::Ready, ""));
    tauri::async_runtime::spawn(run_connection(locale, audio, events.clone(), stop));
    state.sessions.lock().unwrap().insert(
        session,
        Session {
            events,
            _stop_capture: stop_capture,
            _stop_connection: stop_connection,
        },
    );
    Ok(())
}

#[tauri::command]
pub fn read_bing(state: State<'_, SpeechState>, session: u32) -> Result<Vec<SpeechEvent>, String> {
    let sessions = state.sessions.lock().unwrap();
    let session = sessions
        .get(&session)
        .ok_or("Microsoft speech was closed.")?;
    Ok(session.events.drain())
}

#[tauri::command]
pub fn close_bing(state: State<'_, SpeechState>, session: u32) {
    state.sessions.lock().unwrap().remove(&session);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn access_value_matches_vrcnt() {
        let expected = "094CCFE9CC137543C8FC7FEC91C22990B51D144A373F358897C5906F7E2AA24D";
        assert_eq!(sec_ms_gec(1_764_633_600), expected);
        assert_eq!(sec_ms_gec(1_764_633_629), expected);
        assert_eq!(
            sec_ms_gec(1_764_633_630),
            "616D764FC658F5B8AE41EC8FEB7BB903EA3D667E513413E855681E077D736358"
        );
    }

    #[test]
    fn timestamps_match_vrcnt() {
        assert_eq!(timestamp(1_764_633_599), "2025-12-01T23:59:59Z");
        assert_eq!(timestamp(951_782_400), "2000-02-29T00:00:00Z");
        assert_eq!(timestamp(0), "1970-01-01T00:00:00Z");
    }

    #[test]
    fn framing_matches_vrcnt() {
        let hex = |bytes: &[u8]| bytes.iter().map(|b| format!("{b:02x}")).collect::<String>();
        assert_eq!(hex(&wav_header(16_000)), "524946460000000057415645666d74201000000001000100803e0000007d0000020010006461746100000000");
        assert_eq!(
            hex(&binary_message("audio", &[1, 2], "abc", "1", Some("audio/x-wav"), "2025-12-02T00:00:00Z")),
            "0065582d54696d657374616d703a323032352d31322d30325430303a30303a30305a0d0a506174683a617564696f0d0a582d5265717565737449643a6162630d0a436f6e74656e742d547970653a617564696f2f782d7761760d0a582d53747265616d49643a310102"
        );
        assert_eq!(
            text_message("speech.context", &json!({"audio": {"streams": {"1": null}}}), Some("abc"), None, "2025-12-02T00:00:00Z"),
            "X-Timestamp:2025-12-02T00:00:00Z\r\nPath:speech.context\r\nX-RequestId:abc\r\n\r\n{\"audio\":{\"streams\":{\"1\":null}}}"
        );
        assert!(websocket_url("th-TH", "ABC").ends_with(
            "&Sec-MS-GEC=ABC&Sec-MS-GEC-Version=1-145.0.3800.70&language=th-TH&profanity=raw"
        ));
    }

    #[test]
    fn server_messages_become_events() {
        assert_eq!(
            parse_text("X-RequestId:1\r\nPath:speech.hypothesis\r\n\r\n{\"Text\":\" hello \"}"),
            Some(ServerEvent::Hypothesis("hello".into()))
        );
        assert_eq!(
            parse_text("Path: speech.phrase\r\n\r\n{\"RecognitionStatus\":\"Success\",\"DisplayText\":\"Hello.\"}"),
            Some(ServerEvent::Phrase("Hello.".into()))
        );
        assert_eq!(
            parse_text("Path:turn.start\r\n\r\n{\"context\":{\"serviceTag\":\"tag\"}}"),
            Some(ServerEvent::TurnStart(Some("tag".into())))
        );
        let mut binary = binary_message("turn.end", b"{}", "x", "1", None, "t");
        assert_eq!(parse_binary(&binary), Some(ServerEvent::TurnEnd));
        binary.truncate(5);
        assert_eq!(parse_binary(&binary), None);
        assert_eq!(parse_text("Path:speech.startDetected\r\n\r\n{}"), None);
    }

    #[test]
    fn resampling_produces_16_khz() {
        for rate in [8_000, 16_000, 44_100, 48_000] {
            let mut downsampler = Downsampler::new(rate);
            for _ in 0..rate {
                downsampler.push(0.5);
            }
            let produced = downsampler.ready.len() as i64;
            assert!(
                (produced - 16_000).abs() <= 1,
                "{rate} Hz gave {produced} samples"
            );
            assert!(downsampler
                .ready
                .iter()
                .all(|&sample| sample == (0.5 * f32::from(i16::MAX)) as i16));
            let chunks = downsampler.take_chunks();
            assert_eq!(chunks.len(), 10);
            assert!(chunks.iter().all(|chunk| chunk.len() == CHUNK_SAMPLES * 2));
        }
    }

    #[test]
    fn full_audio_queue_drops_oldest() {
        let queue = AudioQueue::default();
        for index in 0..MAX_QUEUED_CHUNKS + 3 {
            queue.push(vec![index as u8]);
        }
        let chunks = queue.take();
        assert_eq!(chunks.len(), MAX_QUEUED_CHUNKS);
        assert_eq!(chunks[0], vec![3]);
    }

    #[test]
    fn inputs_are_bounded_plain_text() {
        assert!(valid_locale("th-TH") && !valid_locale("th TH") && !valid_locale(""));
        assert!(valid_microphone(
            "Headset Microphone (Index HMD) (28de:2102)"
        ));
        assert!(!valid_microphone("Mic\n") && !valid_microphone(&"x".repeat(257)));
    }

    /// Streams a WAV file to Microsoft and expects a transcript. Network, so run on demand:
    /// `VRCNT_TEST_WAV=path LOCALE=en-US EXPECT=word cargo test -- --ignored live_recognition`
    #[test]
    #[ignore]
    fn live_recognition() {
        let path = std::env::var("VRCNT_TEST_WAV").expect("VRCNT_TEST_WAV");
        let locale = std::env::var("LOCALE").unwrap_or_else(|_| "en-US".into());
        let expect = std::env::var("EXPECT").unwrap_or_default().to_lowercase();
        let wav = std::fs::read(path).unwrap();
        // Plain PCM16 WAV: channels at 22, rate at 24, samples after the "data" chunk header.
        let channels = usize::from(u16::from_le_bytes([wav[22], wav[23]]));
        let rate = u32::from_le_bytes([wav[24], wav[25], wav[26], wav[27]]);
        let data = wav.windows(4).position(|w| w == b"data").unwrap() + 8;
        let mut downsampler = Downsampler::new(rate);
        for frame in wav[data..].chunks_exact(2 * channels) {
            let sum: f32 = frame
                .chunks_exact(2)
                .map(|s| f32::from(i16::from_le_bytes([s[0], s[1]])) / 32768.0)
                .sum();
            downsampler.push(sum / channels as f32);
        }
        // Trailing silence lets the service finish the phrase.
        for _ in 0..rate * 2 {
            downsampler.push(0.0);
        }
        let chunks = downsampler.take_chunks();
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        runtime.block_on(async {
            let audio = Arc::new(AudioQueue::default());
            let events = Events::default();
            let (_stop_tx, stop) = watch::channel(());
            let task = tokio::spawn(run_connection(locale, audio.clone(), events.clone(), stop));
            for chunk in chunks {
                audio.push(chunk);
                tokio::time::sleep(Duration::from_millis(100)).await;
            }
            let deadline = tokio::time::Instant::now() + Duration::from_secs(15);
            let mut seen = Vec::new();
            while tokio::time::Instant::now() < deadline
                && !seen
                    .iter()
                    .any(|e: &SpeechEvent| e.kind == EventKind::Final)
            {
                seen.extend(events.drain());
                tokio::time::sleep(Duration::from_millis(200)).await;
            }
            task.abort();
            println!("{seen:?}");
            let finals: Vec<_> = seen
                .iter()
                .filter(|e| e.kind == EventKind::Final)
                .map(|e| e.text.to_lowercase())
                .collect();
            assert!(
                finals.iter().any(|text| text.contains(&expect)),
                "no final containing {expect:?}: {seen:?}"
            );
            assert!(
                seen.iter().any(|e| e.kind == EventKind::Partial),
                "no partial results"
            );
        });
    }
}
