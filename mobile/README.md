# Reimu WP 移动端

这里是独立的移动开发工程，桌面构建不依赖它。

## HarmonyOS NEXT

ArkTS + N-API + Rust ARM64 的本地播放原型。源码包含批量导入（最多 50 个文件）、本地索引恢复、AVPlayer 播放和进度、上一首/下一首与随机队列。导入会复制文件到应用目录。曾验证未签名 HAP 的编译和静态包结构，尚未做真机运行或签名验证；没有完整桌面动效、后台媒体会话或移动网易云登录。

从仓库根目录在 PowerShell 执行：

```powershell
.\mobile\tools\doctor.ps1 -Json
.\mobile\tools\build-hap.ps1
node --test mobile/tools/shuffle.test.mjs
```

按需设置 `DEVECO_STUDIO_HOME` 和 `HARMONY_SDK_HOME`。工具链参考为 DevEco Studio、API 26 SDK、Hvigor 6.26.8 与 Rust 的 `aarch64-unknown-linux-ohos` 目标。调试时用 DevEco Studio 打开 `mobile/harmony`，配置自己的签名。本仓库不提供证书、签名账号或 HAP。

## Android

`mobile/android` 是 Dioxus 平台探针，宿主检查不等于 APK 构建或真机支持。需要 Android SDK/NDK、Platform Tools、适配的 Dioxus CLI 和 Rust Android 目标。

## 共享 Rust 模块

`core/` 负责平台配置、沙箱约定和部分可复用逻辑；`bridge/` 提供 JSON/C ABI。运行 `cargo test --locked --manifest-path mobile/Cargo.toml` 验证工作区模块。
