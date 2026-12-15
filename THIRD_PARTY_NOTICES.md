# 第三方声明

- [Reimu Player](https://github.com/fylm-233/Reimu-Player)：播放核心快照位于 `vendor/reimu-core/`，保留其 [MIT 声明](vendor/reimu-core/LICENSE)。
- [Lucide Shuffle 图标](https://lucide.dev/icons/shuffle)：桌面随机播放图标参考了该图标；见随附 [Lucide 许可](licenses/LUCIDE.txt)。
- [ncm-api-rs 0.1.0](https://crates.io/crates/ncm-api-rs/0.1.0)：网易云 Provider 的 Cargo 依赖，版本清单声明 WTFPL；此仓库没有内嵌该依赖的源码。
- 其余 Cargo 依赖由锁文件解析，各自使用原许可。Windows 便携打包脚本会根据 Cargo 元数据生成清单并收集依赖包中附带的许可文本。系统 WebView2、系统字体以及在线提供的封面、音频和歌词不属于项目的 MIT 授权范围。
