// Winc 0.4 file page. Only the main run loop owns the players and writes stdout.
import Accelerate
import AppKit
import AVFoundation
import CoreText
import Foundation
import Darwin

typealias JSON = [String: Any]
var chinese = false
func tr(_ zh: String, _ en: String) -> String { chinese ? zh : en }

func send(_ message: JSON) {
    guard let body = try? JSONSerialization.data(withJSONObject: message, options: .withoutEscapingSlashes) else { return }
    let header = Data("Content-Length: \(body.count)\r\n\r\n".utf8)
    FileHandle.standardOutput.write(header + body)
}

func notify(_ method: String, _ tab: Int, _ fields: JSON) {
    var params = fields
    params["page"] = "audio"
    params["tab"] = tab
    send(["jsonrpc": "2.0", "method": "winc/" + method, "params": params])
}

var pages: [Int: Preview] = [:]
weak var active: Preview?

// The format depends on the file, never on the current playhead position.
struct ClockFace {
    let duration: Double
    var unit: String { duration < 10 ? "s" : "" }

    func display(_ value: Double) -> String {
        if duration < 10 {
            return String(format: duration < 1 ? "%.3f" : "%.2f", value)
        }
        let t = Int(value)
        if duration >= 3600 {
            let places = String(Int(duration) / 3600).count
            return String(format: "%0*d:%02d:%02d", places, t / 3600, t / 60 % 60, t % 60)
        }
        return String(format: "%02d:%02d", t / 60, t % 60)
    }
}

private let outputSpace = CGColorSpace(name: CGColorSpace.sRGB)!

private func ink(_ rgb: Int, _ alpha: CGFloat = 1) -> CGColor {
    CGColor(srgbRed: CGFloat(rgb >> 16) / 255, green: CGFloat(rgb >> 8 & 255) / 255,
            blue: CGFloat(rgb & 255) / 255, alpha: alpha)
}

private enum Color {
    // Winc Ink: primary control fill and the lighter accent for fine details.
    static let action = ink(0x3574F0)
    static let progress = ink(0x548AF7)
    static let surface = ink(0x252930)
    static let outline = ink(0xFFFFFF, 0.12)
    static let rail = ink(0x49505C)
    static let elapsed = ink(0xF1F4FA)
    static let duration = ink(0xA9B2C0)
    static let separator = ink(0x727E8F)
}

private let clockFont = NSFont.monospacedDigitSystemFont(ofSize: 13, weight: .medium)

private func line(_ text: String) -> CTLine {
    let string = NSAttributedString(string: text, attributes: [
        .font: clockFont, .kern: 0, NSAttributedString.Key(kCTForegroundColorFromContextAttributeName as String): true
    ])
    return CTLineCreateWithAttributedString(string)
}

// Input and drawing use the same logical coordinates, including the pixel snap.
// Width and time columns are fixed for the whole lifetime of a track.
struct Bar {
    let body: CGRect
    let button: CGRect
    let track: CGRect
    let total: String
    let unit: String
    let slot: CGFloat
    let showTotal: Bool
    let showTime: Bool
    let scale: CGFloat

    init(size: CGSize, scale: CGFloat, clock: ClockFace) {
        self.scale = scale
        func snap(_ n: CGFloat) -> CGFloat { (n * scale).rounded() / scale }
        total = clock.display(clock.duration)
        unit = clock.unit
        slot = ceil(CTLineGetTypographicBounds(line(total), nil, nil, nil))
        let suffix = unit.isEmpty ? 0.0 : 9.0
        let fullLabel = 2 * slot + suffix + 18
        let leading: CGFloat = 65
        let trailing: CGFloat = 36
        // Shorten only the full-size rail. Narrow panes keep their usable seek area.
        let fixed = leading + trailing + fullLabel
        let preferred = fixed + snap((480 - fixed) * 0.75)
        let width = min(preferred, max(1, floor(size.width * 0.96)))
        let height = min(52, width, size.height)
        body = CGRect(x: snap((size.width - width) / 2), y: snap((size.height - height) / 2),
                      width: width, height: height)
        let buttonX = width < 92 ? body.midX - height / 2 : body.minX
        button = CGRect(x: buttonX, y: body.minY, width: height, height: height).insetBy(dx: 8, dy: 8)
        showTotal = width >= 196 + 2 * slot + suffix
        showTime = width >= 144 + slot + suffix
        let label = showTime ? (showTotal ? fullLabel : slot + suffix) : 0
        let start = snap(body.minX + (width >= 200 ? leading : 58))
        let end = snap(body.maxX - (showTime ? label + trailing : 18))
        let thickness = 2 * max(1, (1.5 * scale).rounded()) / scale
        track = CGRect(x: start, y: snap(body.midY - thickness / 2),
                       width: width < 92 ? 0 : max(0, end - start), height: thickness)
    }

    func draw(in ctx: CGContext, position: CGFloat, elapsed: String, playing: Bool) {
        func pill(_ rect: CGRect) -> CGPath {
            let radius = min(rect.width, rect.height) / 2
            return CGPath(roundedRect: rect, cornerWidth: radius, cornerHeight: radius, transform: nil)
        }
        func text(_ value: String, endingAt right: CGFloat, color: CGColor) {
            let label = line(value)
            let width = CTLineGetTypographicBounds(label, nil, nil, nil)
            ctx.setFillColor(color)
            ctx.textPosition = CGPoint(x: ((right - width) * scale).rounded() / scale,
                                       y: ((body.midY - 4.5) * scale).rounded() / scale)
            CTLineDraw(label, ctx)
        }

        ctx.saveGState()
        ctx.setShadow(offset: CGSize(width: 0, height: -2), blur: 7, color: ink(0, 0.18))
        ctx.setFillColor(Color.surface)
        ctx.addPath(pill(body))
        ctx.fillPath()
        ctx.restoreGState()
        let hairline = min(1 / scale, body.height / 3)
        ctx.setLineWidth(hairline)
        ctx.setStrokeColor(Color.outline)
        ctx.addPath(pill(body.insetBy(dx: hairline / 2, dy: hairline / 2)))
        ctx.strokePath()

        guard body.width >= 32, button.height > 0 else { return }
        ctx.setFillColor(Color.action)
        ctx.fillEllipse(in: button)
        ctx.saveGState()
        ctx.translateBy(x: button.midX, y: button.midY)
        ctx.scaleBy(x: button.width / 36, y: button.height / 36)
        ctx.setFillColor(ink(0xFFFFFF))
        if playing {
            for x in [-5.5, 1.5] {
                ctx.addPath(pill(CGRect(x: x, y: -7, width: 4, height: 14)))
            }
        } else {
            // Tangent arcs meet the straight sides without a corner or a notch.
            let a = CGPoint(x: -4.5, y: 8.75)
            let b = CGPoint(x: 10, y: 0)
            let c = CGPoint(x: -4.5, y: -8.75)
            ctx.move(to: CGPoint(x: a.x, y: 0))
            ctx.addArc(tangent1End: a, tangent2End: b, radius: 1.75)
            ctx.addArc(tangent1End: b, tangent2End: c, radius: 1.75)
            ctx.addArc(tangent1End: c, tangent2End: a, radius: 1.75)
            ctx.closePath()
        }
        ctx.fillPath()
        ctx.restoreGState()

        guard track.width > 0 else { return }
        let length = min(track.width, max(0, position))
        let center = CGPoint(x: track.minX + length, y: track.midY)
        ctx.setFillColor(Color.rail)
        ctx.addPath(pill(track))
        ctx.fillPath()
        ctx.setFillColor(Color.progress)
        if length > 0 {
            ctx.addPath(pill(CGRect(x: track.minX, y: track.minY, width: length, height: track.height)))
            ctx.fillPath()
        }
        ctx.fillEllipse(in: CGRect(x: center.x - 5, y: center.y - 5, width: 10, height: 10))

        guard showTime else { return }
        var right = body.maxX - 19
        if !unit.isEmpty {
            text(unit, endingAt: right, color: Color.duration)
            right -= 9
        }
        if showTotal {
            text(total, endingAt: right, color: Color.duration)
            right -= slot
            text("/", endingAt: right - 6, color: Color.separator)
            right -= 18
        }
        text(elapsed, endingAt: right, color: Color.elapsed)
    }
}

// A wide Retina canvas cannot fit in Winc's inline message budget. In file
// mode the host supplies an empty, disposable output file for this frame.
// Keep that inode, refuse links and never create or truncate a destination.
private struct FrameTarget {
    let token: UInt64
    let path: String

    init?(_ target: JSON?) {
        guard let target, target["remote"] == nil || target["remote"] is NSNull,
              let token = target["token"] as? UInt64,
              let path = target["path"] as? String, path.hasPrefix("/"), !path.utf8.contains(0) else { return nil }
        self.token = token
        self.path = path
    }

    func send(_ data: Data) -> Bool {
        let url = URL(fileURLWithPath: path)
        let dir = url.deletingLastPathComponent()
        guard dir.lastPathComponent.hasPrefix("winc-view-") else { return false }
        let folder = open(dir.path, O_RDONLY | O_DIRECTORY | O_NOFOLLOW | O_CLOEXEC)
        guard folder >= 0 else { return false }
        defer { close(folder) }
        var parent = stat()
        guard fstat(folder, &parent) == 0, parent.st_uid == geteuid(), parent.st_mode & 0o077 == 0 else { return false }
        let fd = openat(folder, url.lastPathComponent, O_WRONLY | O_NOFOLLOW | O_CLOEXEC | O_NONBLOCK)
        guard fd >= 0 else { return false }
        defer { close(fd) }
        var state = stat()
        guard fstat(fd, &state) == 0, state.st_mode & S_IFMT == S_IFREG,
              state.st_uid == geteuid(), state.st_nlink == 1, state.st_size == 0 else { return false }
        return data.withUnsafeBytes { bytes in
            guard let base = bytes.baseAddress else { return false }
            var sent = 0
            while sent < bytes.count {
                let n = Darwin.write(fd, base.advanced(by: sent), bytes.count - sent)
                if n < 0 && errno == EINTR { continue }
                guard n > 0 else { return false }
                sent += n
            }
            return true
        }
    }
}

// Winc consumes top-down straight-alpha RGBA. Keep the drawing in sRGB and
// unpremultiply only after Core Graphics has composited the antialiased edges.
private func picture(_ width: Int, _ height: Int, contentWidth: Int, scale: CGFloat,
                     target: FrameTarget?, draw: (CGContext) -> Void) -> JSON? {
    let stride = contentWidth * 4
    var tile = Data(count: stride * height)
    let ok = tile.withUnsafeMutableBytes { (bytes: UnsafeMutableRawBufferPointer) -> Bool in
        guard let base = bytes.baseAddress,
              let ctx = CGContext(data: base, width: contentWidth, height: height, bitsPerComponent: 8,
                                  bytesPerRow: stride, space: outputSpace,
                                  bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue) else { return false }
        ctx.setAllowsAntialiasing(true)
        ctx.setShouldAntialias(true)
        ctx.setAllowsFontSmoothing(false)
        ctx.setShouldSmoothFonts(false)
        ctx.setShouldSubpixelPositionFonts(true)
        ctx.scaleBy(x: scale, y: scale)
        draw(ctx)
        var buffer = vImage_Buffer(data: base, height: UInt(height), width: UInt(contentWidth), rowBytes: stride)
        var output = buffer
        return vImageUnpremultiplyData_RGBA8888(&buffer, &output, vImage_Flags(kvImageNoFlags)) == kvImageNoError
    }
    guard ok else { return nil }
    let pixels: Data
    if contentWidth == width {
        pixels = tile
    } else {
        // Pad only after rendering. A wider view never rescales pixels or
        // changes rounding in Core Graphics' path rasterizer.
        var frame = Data(count: width * height * 4)
        let lead = (width - contentWidth) / 2 * 4
        frame.withUnsafeMutableBytes { (dest: UnsafeMutableRawBufferPointer) in
            tile.withUnsafeBytes { src in
                guard let a = dest.baseAddress, let b = src.baseAddress else { return }
                for y in 0..<height {
                    (a + lead + y * width * 4).copyMemory(from: b + y * stride, byteCount: stride)
                }
            }
        }
        pixels = frame
    }
    if let target {
        guard target.send(pixels) else { return nil }
        return ["width": width, "height": height, "token": target.token, "bytes": pixels.count]
    }
    return ["width": width, "height": height, "data": pixels.base64EncodedString()]
}

final class Preview {
    private let tab: Int
    private let player: AVAudioPlayer
    private let clock: ClockFace
    private var timer: Timer?
    private var dragging = false

    private struct Frame: Equatable {
        let width, height: Int
        let scale, position: Double
        let elapsed: String
        let playing: Bool
    }
    private var previous: Frame?

    init(_ url: URL, _ tab: Int) throws {
        self.tab = tab
        player = try AVAudioPlayer(contentsOf: url)
        guard player.duration.isFinite, player.duration > 0 else { throw CocoaError(.fileReadCorruptFile) }
        clock = ClockFace(duration: player.duration)
    }

    func show() {
        let label = tr("音频预览，空格播放或暂停，左右键定位。时长 ", "Audio. Space to play or pause, arrow keys to seek. Duration ")
        let canvas: JSON = ["type": "canvas", "id": "bar", "height": 96, "version": 1,
                            "formats": ["rgbaFile", "rgbaBase64"], "label": label + clock.display(clock.duration) + clock.unit]
        let root: JSON = ["type": "box", "grow": true, "align": "center", "children": [canvas]]
        notify("render", tab, ["nodes": [root]])
    }

    private func redraw() {
        notify("redrawCanvas", tab, ["id": "bar"])
    }

    private func clearTimer() {
        timer?.invalidate()
        timer = nil
        if active === self { active = nil }
    }

    func close() {
        clearTimer()
        player.stop()
    }

    func pause() {
        clearTimer()
        player.pause()
        redraw()
    }

    private func togglePlayback() {
        if timer != nil {
            pause()
            return
        }
        active?.pause()
        if player.currentTime >= clock.duration { player.currentTime = 0 }
        guard player.play() else {
            notify("notify", tab, ["message": tr("无法播放，请检查音频输出设备。",
                                                "Cannot start playback. Check your output device.")])
            return
        }
        active = self
        let interval = clock.duration < 10 ? 0.04 : (clock.duration < 90 ? 0.08 : 0.125)
        timer = Timer.scheduledTimer(withTimeInterval: interval, repeats: true) { [weak self] _ in
            guard let page = self else { return }
            if !page.player.isPlaying {
                page.clearTimer()
                page.player.currentTime = 0
            }
            page.redraw()
        }
    }

    private func seek(_ seconds: Double) {
        player.currentTime = min(clock.duration, max(0, seconds))
    }

    private func handle(_ event: JSON, on bar: Bar, offsetX: CGFloat) {
        let kind = event["type"] as? String
        if kind == "cancel" {
            dragging = false
            return
        }
        if kind == "key" {
            let step = clock.duration < 1 ? 0.01 : (clock.duration < 10 ? 0.1 : 1)
            switch event["key"] as? String {
            case "Space", " ", "Enter": togglePlayback()
            case "ArrowLeft": seek(player.currentTime - step)
            case "ArrowRight": seek(player.currentTime + step)
            case "Home": seek(0)
            case "End": seek(clock.duration)
            default: break
            }
            return
        }
        guard let screenX = event["x"] as? Double, let y = event["y"] as? Double else { return }
        let x = screenX - offsetX
        let point = CGPoint(x: x, y: y)
        // The controls are vertically symmetric about the canvas centre, so
        // pointer hit testing works with Winc's top-left origin too.
        switch kind {
        case "down" where event["button"] as? String == "left":
            dragging = bar.track.width > 0 && bar.track.insetBy(dx: -8, dy: -15).contains(point)
            if hypot(x - bar.button.midX, y - bar.button.midY) <= bar.button.width / 2 + 4 {
                dragging = false
                togglePlayback()
            }
        case "move": break
        case "up" where event["button"] as? String == "left": break
        default: return
        }
        if dragging && bar.track.width > 0 {
            seek((x - bar.track.minX) / bar.track.width * clock.duration)
        }
        if kind == "up" { dragging = false }
    }

    func frame(_ params: JSON) -> JSON? {
        guard let width = params["width"] as? Int, let height = params["height"] as? Int,
              let scale = params["scale"] as? Double, scale.isFinite, scale > 0,
              (1...8192).contains(width), (1...8192).contains(height),
              let format = params["format"] as? String else { return nil }
        let target: FrameTarget?
        switch format {
        case "rgbaFile":
            guard width * height * 4 <= 64 << 20,
                  let file = FrameTarget(params["target"] as? JSON) else { return nil }
            target = file
        case "rgbaBase64":
            guard width * height * 4 <= 760 << 10 else { return nil }
            target = nil
        default: return nil
        }
        // Bound the drawing buffer and keep a transparent gutter for the shadow.
        let contentWidth = Int(min(CGFloat(width), ceil(500 * scale)))
        let offsetX = CGFloat((width - contentWidth) / 2) / scale
        let size = CGSize(width: Double(contentWidth) / scale, height: Double(height) / scale)
        guard size.width.isFinite, size.height.isFinite else { return nil }
        let bar = Bar(size: size, scale: scale, clock: clock)
        for event in params["events"] as? [JSON] ?? [] { handle(event, on: bar, offsetX: offsetX) }
        let time = min(clock.duration, max(0, player.currentTime))
        let position = (bar.track.width * scale * time / clock.duration).rounded() / scale
        let next = Frame(width: width, height: height, scale: scale, position: position,
                         elapsed: bar.showTime ? clock.display(time) : "", playing: timer != nil)
        if previous == next, params["initial"] as? Bool == false { return ["unchanged": true] }
        let result = picture(width, height, contentWidth: contentWidth, scale: scale, target: target) { ctx in
            bar.draw(in: ctx, position: position, elapsed: next.elapsed, playing: next.playing)
        }
        if result != nil { previous = next }
        return result
    }
}

func showError(_ tab: Int, _ text: String) {
    let error: JSON = ["type": "text", "tone": "warning", "text": text]
    notify("render", tab, ["nodes": [error]])
}

func receive(_ body: Data) {
    guard let message = try? JSONSerialization.jsonObject(with: body) as? JSON,
          let method = message["method"] as? String else { return }
    let p = message["params"] as? JSON ?? [:]
    if method == "winc/exit" { exit(0) }
    if method == "winc/initialize" {
        chinese = (p["locale"] as? String ?? "en").hasPrefix("zh")
        return
    }
    if let id = message["id"] {
        if method == "winc/canvasFrame", p["page"] as? String == "audio", p["id"] as? String == "bar",
           let tab = p["tab"] as? Int, let page = pages[tab], let frame = page.frame(p) {
            send(["jsonrpc": "2.0", "id": id, "result": frame])
        } else {
            let code = method == "winc/canvasFrame" ? -32800 : -32601
            send(["jsonrpc": "2.0", "id": id, "error": ["code": code, "message": "Page or method unavailable"]])
        }
        return
    }
    guard p["page"] as? String == "audio", let tab = p["tab"] as? Int else { return }
    switch method {
    case "winc/pageOpened", "winc/pageMoved":
        pages.removeValue(forKey: tab)?.close()
        active?.pause()
        guard p["remote"] == nil || p["remote"] is NSNull,
              let path = p["path"] as? String, path.hasPrefix("/") else {
            showError(tab, tr("请从本机打开音频文件。", "Open a local audio file to preview it."))
            return
        }
        do {
            let url = URL(fileURLWithPath: path)
            guard try url.resourceValues(forKeys: [.isRegularFileKey]).isRegularFile == true else {
                throw CocoaError(.fileReadUnsupportedScheme)
            }
            let page = try Preview(url, tab)
            pages[tab] = page
            page.show()
        } catch {
            showError(tab, tr("文件不可读、已损坏或系统不支持该编码。", "Unreadable file or unsupported audio encoding.")
                      + " " + error.localizedDescription)
        }
    case "winc/pageClosed":
        pages.removeValue(forKey: tab)?.close()
    default: break
    }
}

// Read LSP-style byte frames on a worker so the player and timer stay responsive.
DispatchQueue.global(qos: .userInitiated).async {
    defer { DispatchQueue.main.async { exit(0) } }
    while true {
        var length: Int?
        while true {
            guard let line = readLine() else { return }
            let header = line.trimmingCharacters(in: .whitespacesAndNewlines)
            if header.isEmpty { break }
            if header.lowercased().hasPrefix("content-length:") {
                length = Int(header.dropFirst("content-length:".count).trimmingCharacters(in: .whitespaces))
            }
        }
        guard let count = length, (1...16777216).contains(count) else { return }
        var data = Data(count: count)
        let n = data.withUnsafeMutableBytes { fread($0.baseAddress, 1, count, stdin) }
        if n != count { return }
        let body = data
        DispatchQueue.main.async { receive(body) }
    }
}
RunLoop.main.add(Port(), forMode: .default)
RunLoop.main.run()
