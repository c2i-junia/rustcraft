//! The game in a browser page (`web/play/README.md`): the client alone, which joins servers. The
//! page (`web/play/index.html`) fetches this module and the asset pack together, then starts it
//! with the pack's bytes in `globalThis.rustcraftPack`; Bevy draws into the page's canvas
//! `#rustcraft` with WebGPU. Built for wasm32-unknown-unknown only (`tools/dev/web-build.sh`).

#[cfg(target_arch = "wasm32")]
fn main() {
    use wasm_bindgen::JsCast;

    std::panic::set_hook(Box::new(show_panic));
    let global = js_sys::global();
    let key = wasm_bindgen::JsValue::from_str("rustcraftPack");
    let pack = js_sys::Reflect::get(&global, &key)
        .ok()
        .and_then(|pack| pack.dyn_into::<js_sys::Uint8Array>().ok())
        .expect("the page hands the asset pack over in globalThis.rustcraftPack");
    // the page's copy goes, the game's stays for the whole run
    let _ = js_sys::Reflect::delete_property(&global, &key);
    let bytes: &'static [u8] = pack.to_vec().leak();
    if let Err(err) = shared::web_files::install(bytes) {
        panic!("{err}");
    }
    // the commit the page was built from (`tools/dev/web-build.sh`)
    client::set_build(
        option_env!("RUSTCRAFT_COMMIT").unwrap_or("unknown"),
        option_env!("RUSTCRAFT_BRANCH").unwrap_or("unknown"),
        option_env!("RUSTCRAFT_DIRTY") == Some("1"),
    );
    client::run();
}

/// Logs a panic to the console as Bevy would, then shows it over the page, which would otherwise
/// stay frozen on its last frame (`rustcraftFatal` of `web/play/index.html`).
#[cfg(target_arch = "wasm32")]
fn show_panic(info: &std::panic::PanicHookInfo) {
    use wasm_bindgen::JsCast;

    console_error_panic_hook::hook(info);
    let show = js_sys::Reflect::get(&js_sys::global(), &"rustcraftFatal".into());
    if let Some(show) = show
        .ok()
        .and_then(|show| show.dyn_into::<js_sys::Function>().ok())
    {
        let _ = show.call1(&wasm_bindgen::JsValue::NULL, &info.to_string().into());
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn main() {
    eprintln!("rustcraft-web runs in a browser page: build it with tools/dev/web-build.sh");
    std::process::exit(1);
}
