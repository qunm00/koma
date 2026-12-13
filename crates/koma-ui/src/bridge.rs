// The one seam between the Leptos views and the Rust backend. Tauri exposes the
// invoke function on `window.__TAURI__.core.invoke`, which needs
// `withGlobalTauri: true` in tauri.conf.json.

use serde::de::DeserializeOwned;
use serde_json::Value;

#[cfg(target_arch = "wasm32")]
pub async fn invoke<T: DeserializeOwned>(command: &str, args: Value) -> Result<T, String> {
    use wasm_bindgen::JsCast;
    use wasm_bindgen::JsValue;

    let window = web_sys::window().ok_or("koma: no window")?;
    let tauri =
        js_sys::Reflect::get(&window, &JsValue::from_str("__TAURI__")).map_err(|_| missing())?;
    if tauri.is_undefined() {
        return Err(missing());
    }
    let core = js_sys::Reflect::get(&tauri, &JsValue::from_str("core")).map_err(|_| missing())?;
    let invoke_fn: js_sys::Function = js_sys::Reflect::get(&core, &JsValue::from_str("invoke"))
        .map_err(|_| missing())?
        .dyn_into()
        .map_err(|_| missing())?;

    let args_json = args.to_string();
    let args_js = js_sys::JSON::parse(&args_json).map_err(|e| format!("koma: {e:?}"))?;
    let promise: js_sys::Promise = invoke_fn
        .call2(&core, &JsValue::from_str(command), &args_js)
        .map_err(|e| format!("koma: {e:?}"))?
        .dyn_into()
        .map_err(|_| "koma: invoke did not return a promise".to_string())?;

    let value = wasm_bindgen_futures::JsFuture::from(promise)
        .await
        .map_err(|e| format!("koma: {command} failed: {e:?}"))?;

    if value.is_null() {
        return match serde_json::from_str("null") {
            Ok(value) => Ok(value),
            Err(e) => Err(e.to_string()),
        };
    }

    let text = js_sys::JSON::stringify(&value)
        .map_err(|e| format!("koma: {e:?}"))?
        .as_string()
        .ok_or("koma: a command returned something that is not JSON")?;

    serde_json::from_str(&text).map_err(|e| format!("koma: {command} returned {text}: {e}"))
}

#[cfg(not(target_arch = "wasm32"))]
pub async fn invoke<T: DeserializeOwned>(_command: &str, _args: Value) -> Result<T, String> {
    Err("koma: invoke only works inside the webview".to_string())
}

#[cfg(target_arch = "wasm32")]
fn missing() -> String {
    "koma: window.__TAURI__ is missing, so withGlobalTauri is off".to_string()
}
