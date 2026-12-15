#[cfg(target_os = "android")]
fn main() {
    dioxus::launch(App);
}
#[cfg(not(target_os = "android"))]
fn main() {
    println!(
        "Android-only Dioxus platform probe. Use dx build --platform android after SDK/NDK setup."
    );
}
#[cfg(target_os = "android")]
#[dioxus::prelude::component]
fn App() -> dioxus::prelude::Element {
    use dioxus::prelude::*;
    let mut report = use_signal(|| "等待运行共享核心检查".to_string());
    rsx! {style {{include_str!("../../../assets/app.css")}} div {style:"min-height:100vh;background:#0e1011;color:#f5f5f2;padding:28px 22px",
    p {style:"color:#65dfc1;letter-spacing:3px","REIMU / MOBILE"} h1 {style:"font-weight:200;font-size:48px;margin:24px 0","移动端验证"}
    p {"Android · Dioxus · Rust"} button {class:"primary",style:"margin:24px 0",onclick:move |_| {report.set(reimu_mobile_core::dispatch(r#"{"operation":"capabilities"}"#).unwrap().to_string());},"运行共享核心检查"}
    p {style:"overflow-wrap:anywhere","{report}"} p {style:"margin-top:24px;color:#8a9290","当前为平台探针；原生播放、文件授权和安全登录存储待接入。"}
    }}
}
