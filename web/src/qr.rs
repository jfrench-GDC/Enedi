//! Join QR. The vendored generator stays a platform library; this module draws it.

#![cfg(target_arch = "wasm32")]

use wasm_bindgen::prelude::*;
use wasm_bindgen::JsCast;
use wasm_bindgen_futures::JsFuture;
use web_sys::HtmlScriptElement;

use crate::bind;

pub async fn draw(host_id: &str, text: &str, size: i32) -> Result<(), String> {
    load_lib().await?;
    let qrcode = js_sys::Reflect::get(&bind::window(), &JsValue::from_str("qrcode"))
        .map_err(|_| "qrcode library missing".to_string())?;
    let ctor = qrcode
        .dyn_into::<js_sys::Function>()
        .map_err(|_| "qrcode library failed to load".to_string())?;
    let qr = ctor
        .call2(&JsValue::NULL, &JsValue::from(0), &JsValue::from_str("M"))
        .map_err(|_| "qrcode could not start".to_string())?;
    let add = js_sys::Reflect::get(&qr, &JsValue::from_str("addData"))
        .ok()
        .and_then(|value| value.dyn_into::<js_sys::Function>().ok())
        .ok_or_else(|| "qrcode addData missing".to_string())?;
    add.call1(&qr, &JsValue::from_str(text))
        .map_err(|_| "qrcode could not take the join link".to_string())?;
    let make = js_sys::Reflect::get(&qr, &JsValue::from_str("make"))
        .ok()
        .and_then(|value| value.dyn_into::<js_sys::Function>().ok())
        .ok_or_else(|| "qrcode make missing".to_string())?;
    make.call0(&qr)
        .map_err(|_| "qrcode could not make the code".to_string())?;
    let tag = js_sys::Reflect::get(&qr, &JsValue::from_str("createSvgTag"))
        .ok()
        .and_then(|value| value.dyn_into::<js_sys::Function>().ok())
        .ok_or_else(|| "qrcode svg missing".to_string())?;
    let svg = tag
        .call2(&qr, &JsValue::from(size), &JsValue::from(0))
        .ok()
        .and_then(|value| value.as_string())
        .unwrap_or_default();
    if let Some(host) = bind::by_id(host_id) {
        host.set_inner_html(&svg);
        if let Some(node) = host.query_selector("svg").ok().flatten() {
            let _ = node.set_attribute("width", "100%");
            let _ = node.set_attribute("height", "100%");
            if let Ok(el) = node.dyn_into::<web_sys::HtmlElement>() {
                let _ = el.style().set_property("display", "block");
            }
        }
    }
    Ok(())
}

async fn load_lib() -> Result<(), String> {
    if js_sys::Reflect::get(&bind::window(), &JsValue::from_str("qrcode"))
        .ok()
        .and_then(|value| value.dyn_into::<js_sys::Function>().ok())
        .is_some()
    {
        return Ok(());
    }
    let script = bind::document()
        .create_element("script")
        .map_err(|_| "could not load the QR library".to_string())?
        .dyn_into::<HtmlScriptElement>()
        .map_err(|_| "could not load the QR library".to_string())?;
    script.set_src("/qrcode-lib.min.js");
    let promise = js_sys::Promise::new(&mut |resolve, reject| {
        let ok = resolve.clone();
        let fail = reject.clone();
        let onload = Closure::wrap(Box::new(move |_event: web_sys::Event| {
            let _ = ok.call0(&JsValue::NULL);
        }) as Box<dyn FnMut(web_sys::Event)>);
        let onerror = Closure::wrap(Box::new(move |_event: web_sys::Event| {
            let _ = fail.call1(&JsValue::NULL, &JsValue::from_str("qrcode library missing"));
        }) as Box<dyn FnMut(web_sys::Event)>);
        script.set_onload(Some(onload.as_ref().unchecked_ref()));
        script.set_onerror(Some(onerror.as_ref().unchecked_ref()));
        onload.forget();
        onerror.forget();
    });
    if let Some(head) = bind::document().head() {
        let _ = head.append_child(&script);
    } else if let Some(body) = bind::document().body() {
        let _ = body.append_child(&script);
    }
    JsFuture::from(promise)
        .await
        .map_err(|_| "qrcode library missing".to_string())?;
    Ok(())
}
