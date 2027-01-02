mod bar;
mod clock;
#[cfg(target_os = "macos")]
mod playback;
#[cfg(windows)]
#[path = "windows_playback.rs"]
mod playback;
mod protocol;

use anyhow::{bail, ensure, Context, Result};
use bar::Bar;
use base64::{engine::general_purpose::STANDARD, Engine};
#[cfg(target_os = "macos")]
use objc2::rc::autoreleasepool;

#[cfg(windows)]
fn autoreleasepool<T>(f: impl FnOnce(()) -> T) -> T {
    f(())
}
use playback::Player;
use protocol::{notify, receive, send, tr, write_frame, CHINESE};
use serde_json::{json, Value};
use std::{
    collections::HashMap,
    io,
    path::Path,
    sync::{
        atomic::Ordering,
        mpsc::{sync_channel, RecvTimeoutError},
    },
    thread,
    time::Instant,
};

#[derive(PartialEq)]
struct Frame {
    width: usize,
    height: usize,
    scale: f64,
    position: f64,
    elapsed: String,
    playing: bool,
}
struct Page {
    player: Player,
    dragging: bool,
    previous: Option<Frame>,
}
impl Page {
    fn show(&self, tab: u64) -> Result<()> {
        let clock = self.player.clock;
        let label = tr(
            "音频预览，空格播放或暂停，左右键定位。时长 ",
            "Audio. Space to play or pause, arrow keys to seek. Duration ",
        );
        notify(
            tab,
            "render",
            json!({"nodes":[{"type":"box","grow":true,"align":"center","children":[
                {"type":"canvas","id":"bar","height":96,"version":1,"formats":["rgbaFile","rgbaBase64"],
                 "label":format!("{}{}{}",label,clock.display(clock.0),clock.unit())}
            ]}]}),
        )
    }

    // Returns true only for an explicit play/pause action.
    fn event(&mut self, e: &Value, bar: &Bar, offset: f64) -> bool {
        let player = &self.player;
        let clock = player.clock;
        let kind = e["type"].as_str().unwrap_or("");
        match kind {
            "cancel" => {
                self.dragging = false;
                return false;
            }
            "key" => {
                match e["key"].as_str().unwrap_or("") {
                    "Space" | " " | "Enter" => return true,
                    "ArrowLeft" => player.seek(player.time() - clock.step()),
                    "ArrowRight" => player.seek(player.time() + clock.step()),
                    "Home" => player.seek(0.),
                    "End" => player.seek(clock.0),
                    _ => {}
                }
                return false;
            }
            "down" | "up" if e["button"] == "left" => {}
            "move" => {}
            _ => return false,
        }
        let (Some(px), Some(y)) = (e["x"].as_f64(), e["y"].as_f64()) else {
            return false;
        };
        let x = px - offset;
        if kind == "down" {
            if bar.button_at(x, y) {
                self.dragging = false;
                return true;
            }
            self.dragging = bar.track_at(x, y);
        }
        if self.dragging {
            if let Some(fraction) = bar.seek(x) {
                player.seek(fraction * clock.0)
            }
        }
        if kind == "up" {
            self.dragging = false
        }
        false
    }
}

fn redraw(tab: u64) -> Result<()> {
    notify(tab, "redrawCanvas", json!({"id":"bar"}))
}
fn warning(tab: u64, text: &str) -> Result<()> {
    notify(
        tab,
        "render",
        json!({"nodes":[{"type":"text","tone":"warning","text":text}]}),
    )
}

#[derive(Default)]
struct Host {
    pages: HashMap<u64, Page>,
    active: Option<(u64, Instant)>,
}
impl Host {
    fn close(&mut self, tab: u64) {
        if self.active.is_some_and(|(id, _)| id == tab) {
            self.active = None
        }
        self.pages.remove(&tab);
    }
    fn pause(&mut self) -> Result<()> {
        if let Some((id, _)) = self.active.take() {
            self.pages[&id].player.pause();
            redraw(id)?;
        }
        Ok(())
    }
    fn open(&mut self, tab: u64, p: &Value) -> Result<()> {
        self.close(tab);
        self.pause()?;
        let path = Path::new(p["path"].as_str().unwrap_or(""));
        if !p["remote"].is_null() || !path.is_absolute() {
            return warning(
                tab,
                tr(
                    "请从本机打开音频文件。",
                    "Open a local audio file to preview it.",
                ),
            );
        }
        let Ok(player) = Player::open(path) else {
            return warning(
                tab,
                tr(
                    "文件不可读、已损坏或系统不支持该编码。",
                    "Unreadable file or unsupported audio encoding.",
                ),
            );
        };
        let page = Page {
            player,
            dragging: false,
            previous: None,
        };
        page.show(tab)?;
        self.pages.insert(tab, page);
        Ok(())
    }
    fn toggle(&mut self, tab: u64) -> Result<()> {
        let was_active = self.active.is_some_and(|(id, _)| id == tab);
        self.pause()?;
        if was_active {
            return Ok(());
        }
        let player = &self.pages[&tab].player;
        if player.play() {
            self.active = Some((tab, Instant::now() + player.clock.interval()));
        } else {
            notify(
                tab,
                "notify",
                json!({"message":tr("无法播放，请检查音频输出设备。","Cannot start playback. Check your output device.")}),
            )?;
        }
        Ok(())
    }
    fn tick(&mut self) -> Result<()> {
        if let Some((id, due)) = self.active {
            if Instant::now() >= due {
                let player = &self.pages[&id].player;
                if player.playing() {
                    self.active = Some((id, Instant::now() + player.clock.interval()));
                } else {
                    self.active = None;
                    player.seek(0.);
                }
                redraw(id)?;
            }
        }
        Ok(())
    }

    fn frame(&mut self, p: &Value) -> Result<Value> {
        ensure!(p["page"] == "audio" && p["id"] == "bar");
        let tab = p["tab"].as_u64().context("Missing tab")?;
        let width = p["width"].as_u64().context("Missing width")? as usize;
        let height = p["height"].as_u64().context("Missing height")? as usize;
        let scale = p["scale"].as_f64().context("Missing scale")?;
        ensure!(
            (1..=8192).contains(&width)
                && (1..=8192).contains(&height)
                && (0.1..=16.).contains(&scale)
        );
        let bytes = width * height * 4;
        let output = match p["format"].as_str() {
            Some("rgbaFile") if bytes <= 64 << 20 => {
                let target = &p["target"];
                ensure!(target["remote"].is_null());
                let token = target["token"].as_u64().context("Missing token")?;
                let path = Path::new(target["path"].as_str().context("Missing path")?);
                ensure!(path.is_absolute());
                Some((path, token))
            }
            Some("rgbaBase64") if bytes <= 760 << 10 => None,
            _ => bail!("Bad canvas format or size"),
        };
        let clock = self.pages.get(&tab).context("Closed tab")?.player.clock;
        let bar = Bar::new(width, height, scale, clock);
        let offset = ((width - bar.tile) / 2) as f64 / scale;
        if let Some(events) = p["events"].as_array() {
            for e in events {
                if self
                    .pages
                    .get_mut(&tab)
                    .context("Closed tab")?
                    .event(e, &bar, offset)
                {
                    self.toggle(tab)?;
                }
            }
        }
        let page = self.pages.get_mut(&tab).context("Closed tab")?;
        let time = page.player.time();
        let next = Frame {
            width,
            height,
            scale,
            position: bar.position(time / clock.0),
            elapsed: if bar.show_time {
                clock.display(time)
            } else {
                String::new()
            },
            playing: self.active.is_some_and(|(id, _)| id == tab),
        };
        if p["initial"] == false && page.previous.as_ref() == Some(&next) {
            return Ok(json!({"unchanged":true}));
        }
        let pixels = bar.render(width, height, next.position, &next.elapsed, next.playing)?;
        let result = if let Some((path, token)) = output {
            write_frame(path, &pixels)?;
            json!({"width":width,"height":height,"token":token,"bytes":bytes})
        } else {
            json!({"width":width,"height":height,"data":STANDARD.encode(&pixels)})
        };
        page.previous = Some(next);
        Ok(result)
    }

    fn handle(&mut self, message: Value) -> Result<()> {
        let method = message["method"].as_str().unwrap_or("");
        let p = &message["params"];
        if method == "winc/initialize" {
            CHINESE.store(
                p["locale"].as_str().unwrap_or("").starts_with("zh"),
                Ordering::Relaxed,
            );
        } else if let Some(id) = message.get("id") {
            let code = if method == "winc/canvasFrame" {
                if let Ok(frame) = self.frame(p) {
                    return send(json!({"jsonrpc":"2.0","id":id,"result":frame}));
                }
                -32800
            } else {
                -32601
            };
            return send(
                json!({"jsonrpc":"2.0","id":id,"error":{"code":code,"message":"Page or method unavailable"}}),
            );
        } else if p["page"] == "audio" {
            if let Some(tab) = p["tab"].as_u64() {
                match method {
                    "winc/pageOpened" | "winc/pageMoved" => self.open(tab, p)?,
                    "winc/pageClosed" => self.close(tab),
                    _ => {}
                }
            }
        }
        Ok(())
    }
}

fn main() -> Result<()> {
    // Bound queued input. A slow or idle host must not block playback updates.
    let (tx, rx) = sync_channel(2);
    thread::spawn(move || {
        let mut input = io::stdin().lock();
        while let Ok(Some(msg)) = receive(&mut input) {
            if tx.send(msg).is_err() {
                break;
            }
        }
    });
    let mut host = Host::default();
    loop {
        autoreleasepool(|_| host.tick())?;
        let msg = if let Some((_, due)) = host.active {
            match rx.recv_timeout(due.saturating_duration_since(Instant::now())) {
                Ok(msg) => msg,
                Err(RecvTimeoutError::Timeout) => continue,
                Err(RecvTimeoutError::Disconnected) => break,
            }
        } else if let Ok(msg) = rx.recv() {
            msg
        } else {
            break;
        };
        if msg["method"] == "winc/exit" {
            break;
        }
        autoreleasepool(|_| host.handle(msg))?;
    }
    autoreleasepool(|_| drop(host));
    Ok(())
}
