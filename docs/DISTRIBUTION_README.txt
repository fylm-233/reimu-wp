Reimu WP 0.1.0 — Windows x64 测试版

使用方法
完整解压到可写文件夹，双击 ReimuWP.exe，无需命令行启动。
不要在压缩包预览窗口中直接运行。首次打开是空曲库，可导入音乐文件夹，或到设置中登录网易云。

数据与更新
保留 portable.flag 时，索引、设置、缓存和加密会话保存在程序旁的 data 文件夹，首次启动自动创建。
本包不包含开发者的曲库、歌曲、账号、Cookie、缓存或测试音乐。
更新前退出程序，保留自己的 data 文件夹；分享给别人时不要附带自己的 data 文件夹。
不要放入 Program Files 等普通用户不能写入的目录。保持 portable.flag 与程序在一起。

运行环境
面向 Windows 10/11 x64 桌面测试，需要 WebView2 Runtime 和 Microsoft Visual C++ v14 x64 运行库。
若提示缺少 VCRUNTIME140.dll / VCRUNTIME140_1.dll，请安装官方 VC++ x64 运行库。
若界面无法加载，请先检查 WebView2 Runtime。包内有两个官方安装入口，不含运行库安装器本体。
WebView2：https://developer.microsoft.com/en-us/microsoft-edge/webview2/
VC++ x64：https://aka.ms/vc14/vc_redist.x64.exe

测试反馈
本包是未签名的 Release 测试构建，不是安装程序，不启用示例音乐特性。
在线能力受服务端及账号实际权限影响。反馈时请提供操作步骤、Windows 版本、现象与截图；不要发送会话文件或账号 Cookie。
依赖与许可文本见 THIRD_PARTY_NOTICES.txt，文件校验值见 SHA256SUMS.txt。
