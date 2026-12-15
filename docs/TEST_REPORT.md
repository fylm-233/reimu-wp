# 第一轮开发与验证

日期：2026-11-11。环境：Windows、Rust 1.95.0 MSVC、Dioxus 0.7.10、系统 WebView2。

## 构建与后端

- `cargo check -p reimu-core`：通过。
- `cargo build -p reimu-wp`：通过。
- `tools/test.ps1`：后端快照 373 项通过、5 项原有测试忽略；新应用 2 项通过。
- `cargo clippy -p reimu-wp --no-deps -- -D warnings`：通过。后端快照有 8 条未使用清理函数相关警告，未修改原实现来消除这些警告。
- `--smoke-audio`：实际打开 Rodio 输出设备、播放原创 WAV，2 秒后位置约 1.93 秒、总长 32 秒；暂停验证通过。

测试临时目录由 `tools/test.ps1` 限定在新工程 `data/test-temp/`。构建目录、锁文件、WebView 数据、音频与日志均在新工程。

## UI 集成

通过 `--inspect` 启用的本机 WebView 调试接口运行 `node tools/ui-smoke.mjs`。正式启动不开放调试端口。测试在真实 Dioxus WebView 上触发 DOM 事件，并等待 Rust 状态反馈；这不等于真人鼠标/触屏输入测试。

13 组检查通过：

1. 加载 4 首实际可播放的原创合成音频。
2. UI 播放、输出时钟进度、暂停。
3. 上一首、下一首、结束自动续播。
4. 跳转 12 秒、音量改为 25%。
5. 顺序、列表循环、单曲循环。
6. 大小写不敏感的搜索与无结果状态。
7. 收藏切换与恢复原状态。
8. 专辑分组与进入专辑后的筛选。
9. 展开、收回正在播放页。
10. 强调色与应用内减少动态效果开关。
11. 列表进入动画存在实际 `matrix3d` 透视变换，旋转原点在左侧；系统 `prefers-reduced-motion` 能停用动画。
12. 1380、1024、768、600、420、360 像素六档视口，均无页面横向溢出。
13. 手机宽度下的底部导航与展开播放页。

结构化结果：`outputs/ui-report.json`。截图：`outputs/layout-*.png`、`outputs/mobile-now-playing.png`、`outputs/turnstile-in-progress.png`。已实际查看宽屏、420px 曲库与 360px 播放页截图，并修正背景/播放页双滚动条和辅助字号。

Windows computer-use 能读取 UI 可访问性树，但截图多次报 `window capture timed out: timed out waiting on channel`，点击报 `coordinate input geometry is unavailable`。因此未将该路径记为鼠标交互验证通过；改用应用自身 WebView 的浏览器集成测试及截图。

## 原工程隔离

原开发验收：纳入基线的 343 个原工程文件 SHA-256 均未变化。原项目的 `target/`、`backup/`、`outputs/`、`delivery/` 未纳入源文件基线，也未作为新项目输出位置使用。

## 交付

Windows debug 预览：`outputs/Reimu-WP-preview.exe`，18,510,848 字节。它是本地开发预览，不是安装包；要求 WebView2，数据位置目前锚定本工程目录。窄屏运行：`outputs/Reimu-WP-preview.exe --compact`。

尚未完成：原生文件选择器的端到端人工操作、私有真实曲库大规模扫描性能、账号与在线播放 UI、歌词、可编辑自建歌单、媒体会话与托盘迁移、触摸跟随分页、真机逐帧动效对比、其他系统的构建和真机运行。当前播放队列沿用会话曲库顺序；导入曲库和大部分设置暂不持久化。跨平台布局已验证，跨平台发行尚未验证。


## 网易云与音乐库整合更新（2026-11-11）

详见 NETEASE_INTEGRATION.md。现已接入真实网易云 API，原文中“尚未接入”的内容属于首轮历史记录。最终结果以 outputs/online-report.json、outputs/library-cloud-report.json、outputs/ui-report.json 为准。当前 Rust 后端 373 项通过，应用 5 项通过，5 项原后端测试忽略。原工程 343 个基线文件保持一致。
