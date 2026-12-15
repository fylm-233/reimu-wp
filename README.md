# Reimu WP

**Windows Phone Metro 风格的音乐播放器**，用 Rust + Dioxus 构建。它复用 [Reimu Player](https://github.com/fylm-233/Reimu-Player) 的播放核心，但不沿用 System 6 磁带机界面：宽屏上右侧常驻封面和歌词，窄窗则让出内容空间，用底部导航和可展开的播放器接力。

> **English.** Reimu WP is a Windows desktop music player inspired by Windows Phone Metro. It combines a local music library with optional NetEase Cloud Music integration, synced lyrics and Windows media controls. HarmonyOS NEXT is a separate prototype; Android is a platform probe. This is not an app for legacy Windows Phone devices.

## 项目状态

当前源码版本为 **0.1.0（开发预览）**。Windows x64 是已有构建和本机运行记录的平台；暂不承诺 Windows ARM64、macOS 或 Linux 的兼容性。本仓库提供源码和打包脚本，不把开发机的预览包放进 Git。

| 平台 | 当前状态 |
| --- | --- |
| Windows x64 | 桌面主程序，使用 WebView2；有便携构建脚本 |
| HarmonyOS NEXT ARM64 | 独立本地播放原型；已有未签名 HAP 的构建及静态检查记录，尚未真机验收 |
| Android | Dioxus 平台探针，尚无已验证 APK |
| 旧版 Windows Phone | 视觉参考，不是运行目标 |

## 核心功能

| 功能 | 说明 |
| --- | --- |
| 本地曲库 | 导入 MP3、FLAC、WAV、Ogg Vorbis 或递归扫描目录；按歌曲、专辑、艺人浏览，支持搜索和独立本地收藏 |
| 播放队列 | 本地、在线分别维护队列；支持顺序、列表循环、单曲循环与随机。随机使用待播池，支持切回上一首 |
| 网易云音乐 | 搜索、推荐、榜单、歌单和完整分享链接；扫码后访问个人云歌单、喜欢列表及每日推荐。曲目和音质由服务端及账号权限决定 |
| 封面与歌词 | 读取内嵌或同名封面、同名 LRC；可查找在线匹配，歌词支持原文、双语、译文和点击跳转 |
| Metro 界面 | 大标题、文字 Pivot、左侧门轴错峰入场、封面翻转歌词；支持应用和系统的减少动态效果设置 |
| Windows 集成 | 单实例、托盘和关闭行为设置、任务栏缩略图控制、系统媒体会话（SMTC） |

## 安装与构建

环境：Windows x64、Rust MSVC 工具链（开发记录使用 Rust 1.95.0）、Visual Studio C++ Build Tools 和 Windows SDK。运行需要 [WebView2 Runtime](https://learn.microsoft.com/microsoft-edge/webview2/concepts/distribution)；便携构建还需 [Visual C++ x64 运行库](https://aka.ms/vc14/vc_redist.x64.exe)。

打包脚本还使用 Node.js 生成第三方许可清单。

从仓库根目录在 PowerShell 执行：

```powershell
cargo run --locked -p reimu-wp
cargo run --locked -p reimu-wp -- --compact
cargo build --locked --release -p reimu-wp
.\tools\package-windows.ps1
```

发布构建产物为 `target/release/reimu-wp.exe`。打包脚本生成 x64 便携 ZIP 与许可清单；解压后运行 `ReimuWP.exe`，保留旁边的 `portable.flag`。首次获取依赖需要联网；离线构建需先把依赖缓存完整。

## 使用与数据

1. 打开「音乐库」，添加文件夹，或在「设置」中多选音频文件。首次正常启动是空曲库，没有内置歌曲。
2. 从歌曲、专辑或艺人页播放；可在底栏切换播放模式，点封面展开播放器。
3. 要使用网易云账号功能，在「设置」中扫码。退出登录会清除本机保存的会话。

调试版把曲库和设置写入工程的 `data/`；普通 Windows Release 使用 `%LOCALAPPDATA%\ReimuWP`；便携版使用 exe 旁的 `data/`。本地索引使用 SQLite；Windows 登录会话用当前用户的 DPAPI 加密保存。当前播放的本地曲目缺少歌词时，程序可能把歌名、艺人、专辑和时长发给网易云或 LRCLIB 进行匹配；不会为整个曲库批量联网，也不会上传音频文件。

## 项目结构

| 路径 | 内容 |
| --- | --- |
| `src/` | Dioxus 界面、队列、索引、在线接入及 Windows 集成 |
| `assets/` | 本地 CSS 和动效脚本 |
| `vendor/reimu-core/` | 从旧版播放器移植的 Rust 核心，见[来源说明](docs/CORE_PROVENANCE.md) |
| `mobile/` | 独立的 [HarmonyOS NEXT 原型和 Android 探针](mobile/README.md) |
| `tools/` | Windows 打包、测试与 WebView 回归工具 |

## 测试

```powershell
cargo test --locked --workspace
node --test mobile/tools/shuffle.test.mjs
cargo test --locked --manifest-path mobile/Cargo.toml
```

Windows 的 UI 回归需另开终端，以 `cargo run --locked -p reimu-wp --features test-fixtures -- --inspect --test-window` 启动，再按需运行 `node tools/ui-smoke.mjs` 等脚本。调试端口只用于本机测试，不在正常启动时开启。原项目的 [Windows 验证记录](docs/WINDOWS_1215.md) 不代表全新 Windows 系统或手机真机的测试结果。

## 已知限制

- 在线曲目目前先下载、验证，再开始播放，未使用旧核心的流式播放路径。
- 没有评论、MV、播客或云端歌单编辑。旧版 Windows Phone 安装包与移动正式版都未提供。
- 这是独立项目，并非网易云音乐或微软官方客户端。音乐、歌词和封面的权利属于各自权利人，不随本仓库授权。

## 许可与致谢

项目自有代码采用 [MIT License](LICENSE)。移植核心保留 [原项目 MIT 声明](vendor/reimu-core/LICENSE)。[第三方声明](THIRD_PARTY_NOTICES.md)列出图标及依赖来源；各第三方组件仍遵循原许可。感谢原 [Reimu Player](https://github.com/fylm-233/Reimu-Player) 项目及其上游开发者。
