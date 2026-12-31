//! Background thread that owns a [`FrameDecoder`]. The UI sends "I want frame n" requests;
//! requests are coalesced (only the newest matters), which keeps scrubbing and playback
//! responsive even when decoding is slower than the request rate.

use super::decoder::{Frame, FrameDecoder, VideoInfo};
use super::index::VideoIndex;
use std::path::PathBuf;
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::Arc;
use std::thread::JoinHandle;

enum Cmd {
    Request(usize),
    /// Convert this frame with the exact swscale settings (see `Frame::accurate`).
    Refine(usize),
    Shutdown,
}

pub enum Event {
    Opened { info: VideoInfo, index: Arc<VideoIndex> },
    OpenFailed(String),
    Progress(f32),
    Frame(Arc<Frame>),
    Error { frame: usize, message: String },
}

pub struct VideoWorker {
    tx: Sender<Cmd>,
    pub rx: Receiver<Event>,
    handle: Option<JoinHandle<()>>,
}

impl VideoWorker {
    /// `wake` is called whenever an event is queued (use it to request a UI repaint).
    pub fn spawn(path: PathBuf, wake: impl Fn() + Send + 'static) -> Self {
        let (tx, cmd_rx) = channel::<Cmd>();
        let (ev_tx, rx) = channel::<Event>();
        let handle = std::thread::Builder::new()
            .name("framestep-decode".into())
            .spawn(move || {
                let mut last = std::time::Instant::now();
                let mut dec = match FrameDecoder::open_with_progress(&path, &mut |p| {
                    if last.elapsed().as_millis() > 80 {
                        last = std::time::Instant::now();
                        let _ = ev_tx.send(Event::Progress(p));
                        wake();
                    }
                }) {
                    Ok(d) => d,
                    Err(e) => {
                        let _ = ev_tx.send(Event::OpenFailed(e));
                        wake();
                        return;
                    }
                };
                let _ = ev_tx.send(Event::Opened { info: dec.info.clone(), index: dec.index.clone() });
                wake();
                while let Ok(cmd) = cmd_rx.recv() {
                    let (mut want, mut refine) = match cmd {
                        Cmd::Request(n) => (n, false),
                        Cmd::Refine(n) => (n, true),
                        Cmd::Shutdown => return,
                    };
                    // Coalesce: skip to the newest queued request.
                    while let Ok(c) = cmd_rx.try_recv() {
                        match c {
                            Cmd::Request(n) => (want, refine) = (n, false),
                            Cmd::Refine(n) => (want, refine) = (n, true),
                            Cmd::Shutdown => return,
                        }
                    }
                    let res = if refine { dec.frame_accurate(want) } else { dec.frame(want) };
                    let ev = match res {
                        Ok(f) => Event::Frame(f),
                        Err(message) => Event::Error { frame: want, message },
                    };
                    let _ = ev_tx.send(ev);
                    wake();
                }
            })
            .expect("spawn decode thread");
        Self { tx, rx, handle: Some(handle) }
    }

    pub fn request(&self, frame: usize) {
        let _ = self.tx.send(Cmd::Request(frame));
    }

    /// Ask for frame `frame` converted exactly (the answer is an ordinary `Event::Frame` with `accurate == true`).
    pub fn refine(&self, frame: usize) {
        let _ = self.tx.send(Cmd::Refine(frame));
    }
}

impl Drop for VideoWorker {
    fn drop(&mut self) {
        let _ = self.tx.send(Cmd::Shutdown);
        // Don't join: a long decode must not freeze the UI; the thread exits on its own.
        drop(self.handle.take());
    }
}
