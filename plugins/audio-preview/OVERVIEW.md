# 音频预览 · Audio Preview

在 Winc 标签页中试听本机音频。点击播放或暂停，拖动进度条定位。短音效显示小数秒，长音频按需显示小时。适用于 Apple 芯片和 Intel Mac。

Play and seek local audio in a Winc tab on macOS. The native Rust player uses fixed-width time readouts for short effects and multi-hour recordings.

Winc 启动 `${plugin:dir}/.winc-bin/audio-preview`，进程具有当前用户的文件访问权限。音频文件只读，画面可写入 Winc 提供的临时文件。插件不联网。
