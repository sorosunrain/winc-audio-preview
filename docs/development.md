# 给 Winc 开发音频预览插件

本项目以 Winc 0.4.0 的插件协议为基础。开发目录是 [plugins/audio-preview](../plugins/audio-preview)，以下命令均在仓库根目录运行。

<img src="development/audio-preview-short.png" width="500" alt="蓝色播放按钮和 1.72 秒的短音效">

<img src="development/audio-preview.png" width="500" alt="胶囊播放栏，已播放 1 分 13 秒，总长 3 分 17 秒">

## 为什么选代码插件

Winc 的声明式插件可以给文件菜单加一条调用外部播放器的命令。要在编辑器里用一条播放栏控制音频并同步播放位置，使用 `type: "code"` 的文件页面更合适。[Winc 插件手册](https://winc.si/zh-cn/manual/plugins/) 介绍了这两种类型及其权限。

关键配置在 [plugin.json](../plugins/audio-preview/plugin.json)。`contributes.pages[].opens` 决定打开哪些文件。预览音频本身时用普通标签页，省略 `where` 或填写 `"where": "tab"`。清单中的 `"where": "preview"` 用于在源文档旁边显示附加预览，和 `opens` 互斥。Winc 在 macOS 上区分文件名大小写，因此清单列出大写和小写两组模式。[官方清单和协议说明](https://winc.si/schema/plugin.schema.json) 可搜索 `opens`、`canvas` 和 `winc/pageOpened`。

Winc 的 `play` 控件按时间增加一个数值。要听到声音，需要插件自己解码并驱动音频设备。macOS 上的 [playback.rs](../src/playback.rs) 用 Rust 的 `objc2` 绑定调用 [AVAudioPlayer](https://developer.apple.com/documentation/avfaudio/avaudioplayer) 播放。[Windows 播放器](../src/windows_playback.rs) 把 Symphonia 解码的音频按原采样率交给 Rodio 混音器，仅在播放时占用默认输出设备。两个平台都用一个 `canvas` 在透明背景上绘制胶囊、播放键、进度条和时间。拖动时根据指针在轨道上的位置计算目标时间，再交给对应平台的播放器定位。

## 怎么调试

Windows 上需要 MSVC 的 x64 和 ARM64 生成工具。运行 `rustup target add --toolchain stable x86_64-pc-windows-msvc aarch64-pc-windows-msvc`，再运行 `python scripts/build.py`，从第 2 步加载插件。

1. macOS 上确认命令行可以运行 `winc`、`rustup`、`cargo` 和 `python3`，并安装 Xcode 命令行工具。用 `rustup target add --toolchain stable aarch64-apple-darwin x86_64-apple-darwin` 安装两个目标。执行 `python3 scripts/build.py` 构建两个架构并将当前架构的程序放入插件目录下的 `.winc-bin/`。
2. 在「设置 → 模块」检查插件模块。进入「设置 → 插件 → 添加插件 → 加载开发插件」，选择包含 `plugin.json` 的 `plugins/audio-preview`。`build/` 里的两个 ZIP 只包含运行程序，不能当作完整插件导入。
3. 启用前审阅入口代码和程序权限。清单限定了启动命令和脚本参数，但进程按当前用户身份运行，Winc 的权限列表不会把它限制在项目目录。若允许启动，打开匹配的文件，或右键文件选择「打开方式 → 音频预览」。
4. 改 Rust 代码并重新构建后在命令面板搜索插件名，使用「重新启动进程」和「查看输出」。改了清单后重新校验，必要时重新加载开发目录并复核权限。开发目录优先于同 ID 的已安装版本。

要从空模板学习，可在其他目录运行 `winc plugin new --code example.player -o player`。Winc 0.4.0 的示例入口是 Python 3。换成 Rust 时同时修改 `main.command` 和 `permissions`。其他运行资源逐个写入 `main.files`。参考 [Winc 0.4.0 的打包实现](https://github.com/DEEIX-AI/Winc/blob/v0.4.0/crates/winc-app/src/app/plugins/authoring/pack.rs)。

## 消息如何流转

Winc 启动独立进程，通过标准输入输出交换 JSON-RPC 2.0。消息头是 `Content-Length: <UTF-8 字节数>\r\n\r\n`。调试日志应写到标准错误。每个音频标签都有自己的 `tab`，更新消息带上它可以避免多页互相覆盖。

[主循环](../src/main.rs) 用有界通道接收输入。主线程处理播放控制和绘制，播放期间按下次刷新的时间等待消息，暂停时只等待输入。[画布](../src/bar.rs) 在 macOS 上用 Core Text、在 Windows 上用 ab_glyph 绘制固定宽度的时间标签，[时间格式](../src/clock.rs) 由曲目总时长决定。

| 消息 | 本例处理 |
| --- | --- |
| `winc/initialize` | 从 `locale` 选择中文或英文文案。 |
| `winc/pageOpened` | 读取 `tab`、`path` 和 `remote`。只接受本地普通文件，用 `winc/render` 返回居中的单行播放栏。 |
| `winc/canvasFrame` | 按画布尺寸和缩放比例布局。处理点击、拖动和键盘事件后，用 Core Graphics 或 tiny-skia 画出播放栏，返回透明的 RGBA 帧。 |
| `winc/redrawCanvas` | 播放时请求局部刷新。当前时间、播放状态和进度像素均未变化时，下一帧直接返回 `unchanged`。 |
| `winc/pageClosed` | 停止播放，取消刷新并释放该页的播放器。 |

播放栏高度为 52 点，两端半圆的半径为 26 点。常规宽度下，先预留按钮、间距和时间栏，再将进度轨道缩短四分之一，整个播放栏居中。以 1.72 秒音效为例，轨道由 294 点缩至 220.5 点。窄分栏按剩余空间自适应。播放按钮沿用 Winc [墨蓝主题的主按钮色](https://github.com/DEEIX-AI/Winc/blob/v0.4.0/crates/winc-theme/src/palettes.rs)，白色符号居中。进度条使用同主题的浅蓝强调色。时间采用系统等宽数字，按文件总时长预留固定宽度，当前时间向右对齐。布局和点击区域共用同一组坐标，播放期间只画新帧，不重建页面。分栏缩窄时依次隐藏总时长、当前时间和进度条。

在 [Winc 0.4.0 的画布实现](https://github.com/DEEIX-AI/Winc/blob/v0.4.0/crates/winc-app/src/app/plugins/code/views/canvas.rs#L99-L111) 中，内联像素上限为 760 KiB。96 点高的画布在 2 倍屏上超过 506 点宽时，宿主会下调绘制分辨率，再把画面拉伸到编辑区宽度。内容只有一条播放栏，左右的透明区域也会占用额度。

插件同时声明 `rgbaFile` 和 `rgbaBase64`，Winc 优先选择前者。插件在 [宿主准备的临时目录](https://github.com/DEEIX-AI/Winc/blob/v0.4.0/crates/winc-app/src/app/plugins/code/views/wire.rs) 内写入原始 RGBA 帧，并回传令牌和字节数。写入前验证本机目标、目录所有者、空文件、文件类型和链接数，不会创建或截断文件。播放条使用 sRGB，保留半透明边缘。静止时复用上帧，减少临时文件写入。

对应源码可看 [文件匹配](https://github.com/DEEIX-AI/Winc/blob/v0.4.0/crates/winc-app/src/app/plugins/file_pages.rs)、[开页参数](https://github.com/DEEIX-AI/Winc/blob/v0.4.0/crates/winc-app/src/app/plugins/code/targets.rs) 和 [画布协议实现](https://github.com/DEEIX-AI/Winc/blob/v0.4.0/crates/winc-app/src/app/plugins/code/views/canvas.rs)。

## 校验与打包

```sh
cargo test --locked
python3 scripts/build.py
winc plugin check plugins/audio-preview
python3 tests/smoke.py
```

[测试脚本](../tests/smoke.py) 以模拟宿主发送消息，生成临时 WAV 和损坏样本。若有 FFmpeg，会再验证 MP3、M4A、AAC、FLAC、CAF、AIF、AIFF 的文件打开和控件结构。只播放静音 WAV。测试对比跨秒和跨分钟的实际输出像素，检查胶囊轮廓、按钮、分隔符和总时长是否稳定。另测 1.72 秒短音效的轨道长度和首尾定位、宽至 2560 点的 Retina 画布、两种传输方式、蓝色与边缘像素、输出文件保护、窄分栏、键盘、拖动、暂停、播放结束归零、标签隔离和退出。

Windows 原生测试额外使用内存混音器验证暂停位置、播放中跳转、播完和关闭标签后的停止行为，这项测试无需声卡。

正式发布使用 [GitHub Actions 构建记录](../.github/workflows/build.yml) 中的两个系统各自的双架构 ZIP。在同一仓库发布 GitHub Release，将各自的下载地址、文件大小和 SHA-256 填入 `main.binaries`。按 [Winc 注册指南](https://github.com/DEEIX-AI/winc-registry/blob/main/.github/CONTRIBUTING.zh-CN.md) 提交固定版本和完整提交 SHA，并附上工作流运行链接。
