# 播放核心来源

`vendor/reimu-core` 源自 [fylm-233/Reimu-Player](https://github.com/fylm-233/Reimu-Player) 的 Rust 播放核心，保留[原 MIT 声明](../vendor/reimu-core/LICENSE)。这份项目快照包括音频、曲库、Provider、专辑色彩提取及配套模块，并使用独立的 Cargo 清单和入口；不需要在旁边另行克隆原项目。

桌面 UI 基于 Dioxus 重建，没有沿用原版 egui 磁带机界面。第三方依赖继续使用各自许可，见[第三方声明](../THIRD_PARTY_NOTICES.md)。
