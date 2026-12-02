#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn parses_provider_responses_and_rejects_missing_text() {
        assert_eq!(
            parse_response(
                "free",
                &serde_json::json!({"sentences":[{"trans":"Hello "},{"trans":"world"}]})
            )
            .unwrap(),
            "Hello world"
        );
        assert_eq!(
            parse_response(
                "google",
                &serde_json::json!({"data":{"translations":[{"translatedText":"Tom &amp; Jerry"}]}})
            )
            .unwrap(),
            "Tom & Jerry"
        );
        assert!(parse_response("gemini", &serde_json::json!({"candidates":[]})).is_err());
    }
    #[test]
    fn validates_and_builds_provider_requests() {
        let client = reqwest::Client::new();
        let p = Preferences {
            provider: "google".into(),
            gemini_model: "models/gemini-2.5-flash".into(),
        };
        let request = build_request(
            &client,
            &p,
            Some("fixture-google".into()),
            "hello",
            "en",
            "th",
        )
        .unwrap()
        .build()
        .unwrap();
        assert_eq!(request.method(), reqwest::Method::POST);
        assert_eq!(request.url().host_str(), Some("translation.googleapis.com"));
        assert_eq!(request.headers()["x-goog-api-key"], "fixture-google");
        assert!(!request.url().as_str().contains("fixture-google"));
        let body: Value =
            serde_json::from_slice(request.body().unwrap().as_bytes().unwrap()).unwrap();
        assert_eq!(
            body,
            json!({"q":"hello","source":"en","target":"th","format":"text"})
        );
        let auto = build_request(
            &client,
            &p,
            Some("fixture-google".into()),
            "hello",
            "auto",
            "th",
        )
        .unwrap()
        .build()
        .unwrap();
        let body: Value = serde_json::from_slice(auto.body().unwrap().as_bytes().unwrap()).unwrap();
        assert!(body.get("source").is_none());
        let free = Preferences {
            provider: "free".into(),
            ..p.clone()
        };
        let request = build_request(&client, &free, None, "hello", "en", "th")
            .unwrap()
            .build()
            .unwrap();
        assert_eq!(request.method(), reqwest::Method::GET);
        assert_eq!(request.url().host_str(), Some("translate.googleapis.com"));
        assert!(!request.headers().contains_key("x-goog-api-key"));
        let p = Preferences {
            provider: "gemini".into(),
            ..p
        };
        let request = build_request(
            &client,
            &p,
            Some("fixture-gemini".into()),
            "hello",
            "en",
            "th",
        )
        .unwrap()
        .build()
        .unwrap();
        assert_eq!(request.method(), reqwest::Method::POST);
        assert_eq!(
            request.url().host_str(),
            Some("generativelanguage.googleapis.com")
        );
        assert_eq!(
            request.url().path(),
            "/v1beta/models/gemini-2.5-flash:generateContent"
        );
        assert_eq!(request.headers()["x-goog-api-key"], "fixture-gemini");
        assert!(!request.url().as_str().contains("fixture-gemini"));
        let body: Value =
            serde_json::from_slice(request.body().unwrap().as_bytes().unwrap()).unwrap();
        assert!(body["systemInstruction"]["parts"][0]["text"]
            .as_str()
            .unwrap()
            .contains("en"));
        assert_eq!(body["contents"][0]["parts"][0]["text"], "hello");
        assert!(build_request(&client, &p, None, "hello", "en", "th").is_err());
    }
    #[test]
    fn gemini_only_returns_completed_visible_text() {
        let response = json!({"candidates":[{"finishReason":"STOP","content":{"parts":[{"thought":true,"text":"secret reasoning"},{"text":"translated"}]}}]});
        assert_eq!(parse_response("gemini", &response).unwrap(), "translated");
        for reason in ["MAX_TOKENS", "SAFETY", "RECITATION"] {
            let mut response = response.clone();
            response["candidates"][0]["finishReason"] = json!(reason);
            assert!(parse_response("gemini", &response).is_err());
        }
        assert!(parse_response("gemini", &json!({"candidates":[{"finishReason":"STOP","content":{"parts":[{"thought":true,"text":"hidden"}]}}]})).is_err());
    }
    #[test]
    fn save_rejects_unusable_settings_path_before_writing_credentials() {
        let path = std::env::temp_dir().join(format!("vrcnt-file-{}", std::process::id()));
        std::fs::write(&path, "test").unwrap();
        let state = ServiceState::new(path.clone());
        let result = save_settings(
            &state,
            SettingsInput {
                provider: "free".into(),
                gemini_model: "model".into(),
                google_key: Some("fixture-never-write".into()),
                gemini_key: None,
            },
        );
        std::fs::remove_file(path).unwrap();
        assert!(result.is_err());
    }
    #[test]
    fn save_validates_effective_key_and_rolls_back_on_failure() {
        use std::{cell::RefCell, collections::HashMap};
        let dir = std::env::temp_dir().join(format!("vrcnt-save-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let state = ServiceState::new(dir.clone());
        std::fs::write(&state.path, b"original").unwrap();
        let store = RefCell::new(HashMap::from([(
            "google".to_owned(),
            "old-google".to_owned(),
        )]));
        let read = |name: &str| Ok(store.borrow().get(name).cloned());
        let mut write = |name: &str, key: &str| {
            if name == "gemini" && key == "fail" {
                return Err("fixture failure".into());
            }
            if key.is_empty() {
                store.borrow_mut().remove(name);
            } else {
                store.borrow_mut().insert(name.to_owned(), key.to_owned());
            }
            Ok(())
        };
        let missing = SettingsInput {
            provider: "gemini".into(),
            gemini_model: "model".into(),
            google_key: None,
            gemini_key: None,
        };
        assert!(save_settings_with(&state, missing, &read, &mut write).is_err());
        let update = SettingsInput {
            provider: "free".into(),
            gemini_model: "model".into(),
            google_key: Some("new-google".into()),
            gemini_key: Some("fail".into()),
        };
        assert!(save_settings_with(&state, update, &read, &mut write).is_err());
        assert_eq!(store.borrow().get("google").unwrap(), "old-google");
        assert_eq!(std::fs::read(&state.path).unwrap(), b"original");
        std::fs::remove_dir_all(dir).unwrap();
    }
    #[cfg(windows)]
    #[test]
    fn windows_credentials_round_trip_without_real_keys() {
        let name = format!("test-{}", std::process::id());
        credential::write(&name, "test-key-only").unwrap();
        assert_eq!(
            credential::read(&name).unwrap().as_deref(),
            Some("test-key-only")
        );
        credential::write(&name, "").unwrap();
        assert!(credential::read(&name).unwrap().is_none());
    }
    #[test]
    fn rejects_invalid_settings_without_exposing_keys() {
        assert!(validate_key(&Some("bad\nkey".into())).is_err());
        assert!(validate_preferences(&Preferences {
            provider: "other".into(),
            gemini_model: "model".into()
        })
        .is_err());
        let public = PublicSettings {
            provider: "free".into(),
            gemini_model: "model".into(),
            has_google_key: true,
            has_gemini_key: false,
        };
        let json = serde_json::to_value(public).unwrap();
        assert_eq!(json.as_object().unwrap().len(), 4);
        assert_eq!(json["hasGoogleKey"], true);
        assert!(json.get("googleKey").is_none());
    }
    #[test]
    fn rejects_invalid_model_and_language() {
        assert!(valid_model("gemini-2.5-flash"));
        assert!(!valid_model("https://evil.example/model"));
        assert!(valid_language("zh-CN", false));
        assert!(!valid_language("en&key=secret", false));
        assert!(!valid_language("auto", false));
    }
}
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{path::PathBuf, sync::Mutex, time::Duration};
use tauri::State;

#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
struct Preferences {
    provider: String,
    gemini_model: String,
}
impl Default for Preferences {
    fn default() -> Self {
        Self {
            provider: "free".into(),
            gemini_model: "gemini-2.5-flash".into(),
        }
    }
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SettingsInput {
    provider: String,
    gemini_model: String,
    google_key: Option<String>,
    gemini_key: Option<String>,
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PublicSettings {
    provider: String,
    gemini_model: String,
    has_google_key: bool,
    has_gemini_key: bool,
}
pub struct ServiceState {
    path: PathBuf,
    lock: Mutex<()>,
    client: reqwest::Client,
}
impl ServiceState {
    pub fn new(app_data_dir: PathBuf) -> Self {
        Self {
            path: app_data_dir.join("service-settings.json"),
            lock: Mutex::new(()),
            client: reqwest::Client::builder()
                .user_agent(concat!("VRCNT-Lite/", env!("CARGO_PKG_VERSION")))
                .timeout(Duration::from_secs(20))
                .redirect(reqwest::redirect::Policy::none())
                .build()
                .expect("HTTP client initialization failed"),
        }
    }
    fn preferences(&self) -> Result<Preferences, String> {
        match std::fs::read(&self.path) {
            Ok(data) => {
                let p: Preferences = serde_json::from_slice(&data)
                    .map_err(|_| "Invalid saved service settings".to_string())?;
                validate_preferences(&p)?;
                Ok(p)
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Preferences::default()),
            Err(_) => Err("Could not read service settings".into()),
        }
    }
    fn public(&self, p: Preferences) -> Result<PublicSettings, String> {
        Ok(PublicSettings {
            provider: p.provider,
            gemini_model: p.gemini_model,
            has_google_key: credential::read("google")?.is_some(),
            has_gemini_key: credential::read("gemini")?.is_some(),
        })
    }
}
fn valid_model(s: &str) -> bool {
    let s = s.strip_prefix("models/").unwrap_or(s);
    !s.is_empty()
        && s.len() <= 100
        && s.bytes()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'-' | b'_' | b'.'))
}
fn valid_language(s: &str, source: bool) -> bool {
    (source || s != "auto")
        && !s.is_empty()
        && s.len() <= 35
        && s.split('-').all(|part| {
            !part.is_empty() && part.len() <= 8 && part.bytes().all(|c| c.is_ascii_alphanumeric())
        })
}
fn validate_preferences(p: &Preferences) -> Result<(), String> {
    if !matches!(p.provider.as_str(), "free" | "google" | "gemini") {
        return Err("Invalid translation provider".into());
    }
    if !valid_model(&p.gemini_model) {
        return Err("Invalid Gemini model ID".into());
    }
    Ok(())
}
fn validate_key(key: &Option<String>) -> Result<(), String> {
    if let Some(k) = key {
        if k.len() > 2048 || k.chars().any(|c| c.is_control() || c.is_whitespace()) {
            return Err("Invalid API key".into());
        }
    }
    Ok(())
}
#[tauri::command]
pub fn load_service_settings(state: State<'_, ServiceState>) -> Result<PublicSettings, String> {
    let _guard = state.lock.lock().map_err(|_| "Settings unavailable")?;
    state.public(state.preferences()?)
}
#[tauri::command]
pub fn save_service_settings(
    state: State<'_, ServiceState>,
    settings: SettingsInput,
) -> Result<PublicSettings, String> {
    let _guard = state.lock.lock().map_err(|_| "Settings unavailable")?;
    save_settings(&state, settings)
}
fn save_settings(state: &ServiceState, settings: SettingsInput) -> Result<PublicSettings, String> {
    save_settings_with(state, settings, &credential::read, &mut credential::write)
}
fn save_settings_with(
    state: &ServiceState,
    settings: SettingsInput,
    read: &impl Fn(&str) -> Result<Option<String>, String>,
    write: &mut impl FnMut(&str, &str) -> Result<(), String>,
) -> Result<PublicSettings, String> {
    let p = Preferences {
        provider: settings.provider,
        gemini_model: settings
            .gemini_model
            .strip_prefix("models/")
            .unwrap_or(&settings.gemini_model)
            .to_owned(),
    };
    validate_preferences(&p)?;
    validate_key(&settings.google_key)?;
    validate_key(&settings.gemini_key)?;
    let parent = state.path.parent().ok_or("Invalid settings path")?;
    std::fs::create_dir_all(parent).map_err(|_| "Could not create settings directory")?;
    let temp = state.path.with_extension("json.tmp");
    let data = serde_json::to_vec(&p).map_err(|_| "Could not encode settings")?;
    std::fs::write(&temp, data).map_err(|_| "Could not save settings")?;
    let result = (|| {
        let old_google = read("google")?;
        let old_gemini = read("gemini")?;
        let google = settings
            .google_key
            .as_deref()
            .or(old_google.as_deref())
            .filter(|k| !k.is_empty());
        let gemini = settings
            .gemini_key
            .as_deref()
            .or(old_gemini.as_deref())
            .filter(|k| !k.is_empty());
        if p.provider == "google" && google.is_none() {
            return Err("Google Cloud API key is not configured".into());
        }
        if p.provider == "gemini" && gemini.is_none() {
            return Err("Gemini API key is not configured".into());
        }
        let public = PublicSettings {
            provider: p.provider.clone(),
            gemini_model: p.gemini_model.clone(),
            has_google_key: google.is_some(),
            has_gemini_key: gemini.is_some(),
        };
        let mut google_changed = false;
        let mut gemini_changed = false;
        let commit = (|| {
            if let Some(key) = &settings.google_key {
                write("google", key)?;
                google_changed = true;
            }
            if let Some(key) = &settings.gemini_key {
                write("gemini", key)?;
                gemini_changed = true;
            }
            replace_file(&temp, &state.path)?;
            Ok::<(), String>(())
        })();
        if let Err(error) = commit {
            let rollback_google =
                !google_changed || write("google", old_google.as_deref().unwrap_or("")).is_ok();
            let rollback_gemini =
                !gemini_changed || write("gemini", old_gemini.as_deref().unwrap_or("")).is_ok();
            return if rollback_google && rollback_gemini {
                Err(error)
            } else {
                Err("Could not save settings or restore stored API keys".into())
            };
        }
        Ok(public)
    })();
    if result.is_err() {
        let _ = std::fs::remove_file(&temp);
    }
    result
}

#[cfg(windows)]
fn replace_file(from: &std::path::Path, to: &std::path::Path) -> Result<(), String> {
    use std::os::windows::ffi::OsStrExt;
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn MoveFileExW(old: *const u16, new: *const u16, flags: u32) -> i32;
    }
    let from: Vec<u16> = from.as_os_str().encode_wide().chain(Some(0)).collect();
    let to: Vec<u16> = to.as_os_str().encode_wide().chain(Some(0)).collect();
    if unsafe { MoveFileExW(from.as_ptr(), to.as_ptr(), 1 | 8) } == 0 {
        return Err("Could not save settings".into());
    }
    Ok(())
}
#[cfg(not(windows))]
fn replace_file(from: &std::path::Path, to: &std::path::Path) -> Result<(), String> {
    std::fs::rename(from, to).map_err(|_| "Could not save settings".into())
}
fn parse_response(provider: &str, body: &Value) -> Result<String, String> {
    let text = match provider {
        "free" => body
            .get("sentences")
            .and_then(Value::as_array)
            .map(|sentences| {
                sentences
                    .iter()
                    .filter_map(|s| s.get("trans").and_then(Value::as_str))
                    .collect::<String>()
            }),
        "google" => body
            .pointer("/data/translations/0/translatedText")
            .and_then(Value::as_str)
            .map(|s| html_escape::decode_html_entities(s).into_owned()),
        "gemini" => body
            .pointer("/candidates/0")
            .filter(|candidate| {
                candidate.get("finishReason").and_then(Value::as_str) == Some("STOP")
            })
            .and_then(|candidate| candidate.pointer("/content/parts"))
            .and_then(Value::as_array)
            .map(|parts| {
                parts
                    .iter()
                    .filter(|part| part.get("thought").and_then(Value::as_bool) != Some(true))
                    .filter_map(|part| part.get("text").and_then(Value::as_str))
                    .collect::<String>()
            }),
        _ => None,
    };
    text.filter(|s| !s.trim().is_empty())
        .ok_or_else(|| "Translation provider returned no text".into())
}
fn build_request(
    client: &reqwest::Client,
    p: &Preferences,
    key: Option<String>,
    text: &str,
    source: &str,
    target: &str,
) -> Result<reqwest::RequestBuilder, String> {
    validate_preferences(p)?;
    Ok(match p.provider.as_str() {
        "free" => client
            .get("https://translate.googleapis.com/translate_a/single")
            .query(&[
                ("client", "gtx"),
                ("dt", "t"),
                ("dj", "1"),
                ("sl", source),
                ("tl", target),
                ("q", text),
            ]),
        "google" => {
            let key = key
                .filter(|k| !k.is_empty())
                .ok_or("Google Cloud API key is not configured")?;
            let mut body = json!({"q": text, "target": target, "format": "text"});
            if source != "auto" {
                body["source"] = json!(source);
            }
            client
                .post("https://translation.googleapis.com/language/translate/v2")
                .header("x-goog-api-key", key)
                .json(&body)
        }
        "gemini" => {
            let key = key
                .filter(|k| !k.is_empty())
                .ok_or("Gemini API key is not configured")?;
            let instruction = format!(
                "Translate the user text from {} to {}. Return only the translation.",
                source, target
            );
            let model = p
                .gemini_model
                .strip_prefix("models/")
                .unwrap_or(&p.gemini_model);
            client.post(format!("https://generativelanguage.googleapis.com/v1beta/models/{}:generateContent", model)).header("x-goog-api-key", key)
                .json(&json!({"systemInstruction":{"parts":[{"text":instruction}]},"contents":[{"role":"user","parts":[{"text":text}]}]}))
        }
        _ => return Err("Invalid translation provider".into()),
    })
}
#[tauri::command]
pub async fn translate(
    state: State<'_, ServiceState>,
    text: String,
    source: String,
    target: String,
) -> Result<String, String> {
    if !valid_language(&source, true) || !valid_language(&target, false) {
        return Err("Invalid language code".into());
    }
    if text.is_empty() || source.eq_ignore_ascii_case(&target) {
        return Ok(text);
    }
    if text.len() > 30_000 {
        return Err("Text is too long to translate".into());
    }
    let (p, key) = {
        let _guard = state.lock.lock().map_err(|_| "Settings unavailable")?;
        let p = state.preferences()?;
        let key = if p.provider == "free" {
            None
        } else {
            credential::read(&p.provider)?
        };
        (p, key)
    };
    let request = build_request(&state.client, &p, key, &text, &source, &target)?;
    let response = request
        .send()
        .await
        .map_err(|_| "Translation request failed or timed out")?;
    let status = response.status();
    if !status.is_success() {
        return Err(match status.as_u16() {
            401 | 403 => "Translation provider rejected the key, access, or quota",
            429 => "Translation provider rate limit or quota exceeded",
            _ => "Translation provider request failed",
        }
        .into());
    }
    let body: Value = response
        .json()
        .await
        .map_err(|_| "Translation provider returned an invalid response")?;
    parse_response(&p.provider, &body)
}
#[cfg(windows)]
mod credential {
    use windows_sys::Win32::{
        Foundation::{GetLastError, ERROR_NOT_FOUND},
        Security::Credentials::{
            CredDeleteW, CredFree, CredReadW, CredWriteW, CREDENTIALW, CRED_PERSIST_LOCAL_MACHINE,
            CRED_TYPE_GENERIC,
        },
    };
    fn target(name: &str) -> Vec<u16> {
        format!("VRCNT-Lite/{name}\0").encode_utf16().collect()
    }
    pub fn read(name: &str) -> Result<Option<String>, String> {
        let target = target(name);
        let mut cred: *mut CREDENTIALW = std::ptr::null_mut();
        if unsafe { CredReadW(target.as_ptr(), CRED_TYPE_GENERIC, 0, &mut cred) } == 0 {
            return if unsafe { GetLastError() } == ERROR_NOT_FOUND {
                Ok(None)
            } else {
                Err("Could not read stored API key".into())
            };
        }
        let value = unsafe {
            let bytes = if (*cred).CredentialBlobSize == 0 {
                &[][..]
            } else {
                std::slice::from_raw_parts(
                    (*cred).CredentialBlob,
                    (*cred).CredentialBlobSize as usize,
                )
            };
            let value = String::from_utf8(bytes.to_vec())
                .map_err(|_| "Stored API key is invalid".to_string());
            CredFree(cred.cast());
            value?
        };
        Ok(Some(value))
    }
    pub fn write(name: &str, key: &str) -> Result<(), String> {
        let mut target = target(name);
        if key.is_empty() {
            if unsafe { CredDeleteW(target.as_ptr(), CRED_TYPE_GENERIC, 0) } == 0
                && unsafe { GetLastError() } != ERROR_NOT_FOUND
            {
                return Err("Could not remove stored API key".into());
            }
            return Ok(());
        }
        let cred = CREDENTIALW {
            Type: CRED_TYPE_GENERIC,
            TargetName: target.as_mut_ptr(),
            CredentialBlobSize: key.len() as u32,
            CredentialBlob: key.as_ptr() as *mut u8,
            Persist: CRED_PERSIST_LOCAL_MACHINE,
            ..Default::default()
        };
        if unsafe { CredWriteW(&cred, 0) } == 0 {
            return Err("Could not save API key".into());
        }
        Ok(())
    }
}
#[cfg(not(windows))]
mod credential {
    pub fn read(_: &str) -> Result<Option<String>, String> {
        Err("Secure API key storage is supported on Windows only".into())
    }
    pub fn write(_: &str, _: &str) -> Result<(), String> {
        Err("Secure API key storage is supported on Windows only".into())
    }
}
