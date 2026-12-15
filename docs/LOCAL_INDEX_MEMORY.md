# 本地索引、后台刷新与内存验证

2026-11-11，Windows 调试构建；工程 本工程。原工程未修改。

## 行为

- data/library.sqlite3 保存路径、歌曲标签、时长、封面 URI、文件指纹与已添加的音乐目录。WAL 模式，SQLite 页面缓存上限约 2 MiB/连接。
- 旧 data/library.json 首次迁移，保留 JSON 原文件。启动读取索引，不 canonicalize、stat 或打开每个源音频，不重新读取 TF 卡封面。首次旧数据迁移仍有一次本机文件转换成本。
- 启动 3 秒后后台检查目录，此后每 5 分钟检查一次；“刷新新增”可手动触发。没有使用不可靠的目录修改时间来跳过整个目录树。
- 比较音频大小、修改时间及同名/目录封面文件指纹，未变化的记录直接复用。新增和变化文件才重新读标签、时长、封面。目录枚举在后台仍会发生，慢卡实际扫描用时不会凭空消失。
- 单扫描读取线程，64 首或 150ms 批次提交；播放时每个待解析文件让出 4ms。数据源离线/文件缺失保留记录，显示“设备离线”；枚举失败不会批量删除记录。
- 内容相同的封面共用 data/cover-cache/{hash}.jpg，最长边 384px、JPEG 质量 78。解码限制 8192px 与 64 MiB，输入上限 12 MiB。两条异步协议工作线程供 WebView 读取本机封面，不在 UI 线程执行磁盘读取。
- Arc 共享曲目数据，播放进度快照不深拷贝曲库。歌曲、专辑、艺人和播放队列分页，每页最多 50 项；搜索覆盖完整索引。索引元数据仍会整体载入内存，尚未改为 SQL 分页。

## 内存对比

同一批 96 首本地 WAV（硬链接）及同一目录封面，1380px 桌面窗口，空闲音乐库。旧版在启动时提取封面，新版完成首次建索引后重启。两者均为 Windows debug 构建、独立测试 WebView profile、相同检查端口。

| 指标 | 优化前 | 优化后 |
| --- | ---: | ---: |
| Rust 主进程 Private Bytes | 197,046,272 B（187.9 MiB） | 10,227,712 B（9.8 MiB） |
| 主进程 + WebView2 子进程 + conhost Private Bytes | 574,382,080 B（547.8 MiB） | 284,971,008 B（271.8 MiB） |
| 同上 Working Set | 715,657,216 B | 437,964,800 B |
| 曲目 DOM 行数 | 96 | 50 |
| DOM 内嵌 Base64 封面字符数 | 25,479,766 | 0 |

Private Bytes 合计降低约 50.4%。指标为进程树私有提交内存，包含 WebView2 的固定开销；不是可执行文件体积，也不是所有场景的峰值。不同封面、长时间播放、在线缓存、显卡驱动及 WebView2 版本会影响实际数值；本轮未用真实慢 TF 卡做硬件吞吐量测试。

原始结果：outputs/memory-before-processes.json、memory-after-processes.json、memory-before-ui.json、memory-after-ui.json、index-memory-comparison.json。

## 验证

- tools/test.ps1：后端 373 passed / 5 ignored；应用 13 passed；应用 clippy -D warnings 通过；343 个原工程源文件哈希通过。
- 增量扫描单测：初次解析、未变化零重读、改变文件大小后重读、离线保留。迁移单测验证不存在的音乐源仍能读取缓存，迁移后不再读取 JSON 备份。
- 缩略图单测：1200×800 图片变为 384×256、内容去重、无 Base64 URI、拒绝路径越界。快照单测验证共享数据与写入时隔离。
- tools/index-memory-smoke.mjs：96 首分成 50+46 项；本地协议图片实际解码成功；精选曲目选择及暂停；再次刷新新增/更新 0、复用 96；1380/420/320px 无横向溢出。
- tools/large-index-smoke.mjs：5000 条源目录不存在的索引仍能浏览，每页 50 项；后台离线检查后保留全部歌曲、显示离线；跨页与全库搜索可用。
- tools/hinge-axis-smoke.mjs：5 个动画采样点左门轴不发生上下或左右漂移。
- tools/discovery-stability-smoke.mjs：推荐重复请求无清空、页标题不重播、卡片只进入一次、手机宽度无溢出。

测试使用 data/test-library-*.sqlite3 隔离索引，不向实际曲库注入示例内容。交付 outputs/Reimu-WP-preview.exe 不启用 test-fixtures。
