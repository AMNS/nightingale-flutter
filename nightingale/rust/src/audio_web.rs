//! Sends what `nightingale_core::midi::player` plays to a browser's Web Audio. See audio.rs.
//!
//! The player is in a worker, `web/sound_worker.js`, since reading the instruments takes
//! seconds in which a page could do nothing else. This asks it for sound a little ahead, in
//! short pieces, and has the browser play one after the other.

use nightingale_core::midi::player::{Request, Sequence};
use std::cell::RefCell;
use std::collections::VecDeque;
use std::path::PathBuf;
use wasm_bindgen::closure::Closure;
use wasm_bindgen::{JsCast, JsValue};
use web_sys::{AudioBufferSourceNode, AudioContext, MessageEvent, Worker};

/// Samples in a piece
const PIECE: usize = 1024;
/// What comes before the samples of a piece: how many requests were done before it, where in
/// the performance it begins, or -1, and whether nothing is to be heard any more.
const HEAD: usize = 3;
/// Seconds of sound to have ready. A browser calls timers of a page that isn't seen only
/// once a second, and stopping takes back what hasn't been heard, so a performance has more.
const AHEAD_PLAYING: f64 = 1.5;
const AHEAD: f64 = 0.06;
/// Milliseconds between looking whether there should be more
const TIMER: i32 = 20;

/// Sound that the browser has been given
struct Piece {
    /// When it is heard, in seconds on the browser's clock
    start: f64,
    end: f64,
    /// Where in the performance it begins, in milliseconds
    position: Option<f64>,
    node: AudioBufferSourceNode,
}

struct Output {
    context: AudioContext,
    pieces: VecDeque<Piece>,
    /// How many pieces the worker is still to send
    awaited: usize,
    /// How many requests it has been sent, and which was the last to take back what came
    /// before it.
    asked: u32,
    cut: u32,
    /// Whether there is something to be heard, and whether a performance goes on
    sounding: bool,
    playing: bool,
    /// When the performance began, on the page's clock, in milliseconds
    began: Option<f64>,
}

#[derive(Default)]
struct Audio {
    worker: Option<Worker>,
    /// Whether the instruments are here. The worker may still be reading them.
    fetched: bool,
    problem: Option<String>,
    output: Option<Output>,
}

thread_local! {
    static AUDIO: RefCell<Audio> = RefCell::default();
}

fn text_of(error: JsValue) -> String {
    format!("the browser says {error:?}")
}

impl Audio {
    fn heard_from_worker(&mut self, data: JsValue) {
        if let Some(text) = data.as_string() {
            match text.as_str() {
                "fetched" => self.fetched = true,
                _ => self.problem = Some(text),
            }
            return;
        }
        let Ok(samples) = data.dyn_into::<js_sys::Float32Array>() else {
            return;
        };
        if let Some(output) = &mut self.output {
            let _ = output.take(&samples.to_vec());
        }
        self.fill();
    }

    fn handle(&mut self, request: Request) -> Result<(), String> {
        let Some(worker) = &self.worker else {
            return Err("Nightingale can't play: it has no instruments.".into());
        };
        if let Some(problem) = &self.problem {
            return Err(format!(
                "Nightingale couldn't fetch its instruments: {problem}. Load the page again to \
                 have it try again."
            ));
        }
        if self.output.is_none() {
            // Nothing to be silenced
            if matches!(request, Request::Stop | Request::Feedback(None)) {
                return Ok(());
            }
            self.output = Some(Output::open()?);
        }
        if let Some(output) = &mut self.output {
            output.handle(worker, request).map_err(text_of)?;
        }
        self.fill();
        Ok(())
    }

    /// Have as much sound made as should be ready.
    fn fill(&mut self) {
        if let (Some(output), Some(worker)) = (&mut self.output, &self.worker) {
            let _ = output.fill(worker);
        }
    }
}

impl Output {
    fn open() -> Result<Self, String> {
        // Or an iPhone that is set to be silent has none of it. Only Safari has this.
        let navigator = web_sys::window().map(|w| w.navigator());
        let session = navigator.and_then(|n| js_sys::Reflect::get(&n, &"audioSession".into()).ok());
        if let Some(session) = session.filter(|s| s.is_object()) {
            let _ = js_sys::Reflect::set(&session, &"type".into(), &"playback".into());
        }
        Ok(Self {
            context: AudioContext::new().map_err(text_of)?,
            pieces: VecDeque::new(),
            awaited: 0,
            asked: 0,
            cut: 0,
            sounding: false,
            playing: false,
            began: None,
        })
    }

    fn piece_length(&self) -> f64 {
        PIECE as f64 / self.context.sample_rate() as f64
    }

    /// Seconds from when the browser plays something until it is heard. Speakers are late, those
    /// without a wire by a note or more. Not all browsers know how late.
    fn latency(&self) -> f64 {
        let ask = |what: &str| {
            js_sys::Reflect::get(&self.context, &what.into())
                .ok()?
                .as_f64()
        };
        let mut known = ["outputLatency", "baseLatency"].into_iter().filter_map(ask);
        known.find(|l| *l > 0.0).unwrap_or(0.0)
    }

    fn fill(&mut self, worker: &Worker) -> Result<(), JsValue> {
        let now = self.context.current_time();
        let heard = now - self.latency();
        while self.pieces.front().is_some_and(|p| p.end < heard) {
            self.pieces.pop_front();
        }
        if !self.sounding {
            return Ok(());
        }
        let ahead = if self.playing { AHEAD_PLAYING } else { AHEAD };
        let ready = self.pieces.back().map_or(0.0, |p| (p.end - now).max(0.0));
        let wanted = ((ahead - ready) / self.piece_length()).ceil() as usize;
        let more = wanted.saturating_sub(self.awaited);
        if more > 0 {
            let rate = JsValue::from(self.context.sample_rate());
            worker.post_message(&js_sys::Array::of2(&rate, &(more as u32).into()))?;
            self.awaited += more;
        }
        Ok(())
    }

    /// Have the browser play a piece.
    fn take(&mut self, data: &[f32]) -> Result<(), JsValue> {
        let (head, samples) = data.split_at(HEAD);
        let done = head[0] as u32;
        if done < self.cut {
            return Ok(());
        }
        self.awaited = self.awaited.saturating_sub(1);
        let position = (head[1] >= 0.0).then_some(head[1] as f64);
        if done == self.asked {
            self.sounding = position.is_some() || head[2] == 0.0;
            self.playing &= position.is_some();
        }

        let now = self.context.current_time();
        // A bit later when it begins, or it would already be too late
        let start = self.pieces.back().map(|p| p.end).filter(|end| *end > now);
        let start = start.unwrap_or(now + 0.02);
        let rate = self.context.sample_rate();
        let buffer = self.context.create_buffer(2, PIECE as u32, rate)?;
        for (side, one) in samples.chunks(PIECE).enumerate() {
            buffer.copy_to_channel(one, side as i32)?;
        }
        let node = self.context.create_buffer_source()?;
        node.set_buffer(Some(&buffer));
        node.connect_with_audio_node(&self.context.destination())?;
        node.start_with_when(start)?;
        if let (None, Some(ms)) = (self.began, position) {
            self.began = Some(page_time() + (start - now + self.latency()) * 1000.0 - ms);
        }
        self.pieces.push_back(Piece {
            start,
            end: start + self.piece_length(),
            position,
            node,
        });
        Ok(())
    }

    fn handle(&mut self, worker: &Worker, request: Request) -> Result<(), JsValue> {
        // Browsers keep pages quiet until the user does something.
        let _ = self.context.resume();
        self.asked += 1;
        let play = matches!(request, Request::Play(_));
        if play || matches!(request, Request::Stop) {
            // Take back what hasn't been heard.
            self.cut = self.asked;
            self.awaited = 0;
            for piece in self.pieces.drain(..) {
                #[allow(deprecated)] // The new one is of a class that this one is not cast to.
                let _ = piece.node.stop();
            }
            self.playing = play;
            if play {
                self.began = None;
            }
        }
        self.sounding = true;
        let numbers = js_sys::Float64Array::from(request.to_numbers().as_slice());
        worker.post_message(&numbers)
    }

    /// Where in the performance what is heard now is
    fn position(&self) -> Option<u64> {
        let heard = self.context.current_time() - self.latency();
        let Some(piece) = self.pieces.iter().find(|p| heard < p.end) else {
            // It has yet to begin, or more has yet to come.
            let last = self.pieces.back().and_then(|p| p.position);
            return self.playing.then_some(last.unwrap_or(0.0) as u64);
        };
        let since = (heard - piece.start).max(0.0) * 1000.0;
        piece.position.map(|ms| (ms + since) as u64)
    }
}

/// Milliseconds on the page's clock, which MIDI's messages have the time of too
pub fn page_time() -> f64 {
    let performance = web_sys::window().and_then(|w| w.performance());
    performance.map_or(0.0, |p| p.now())
}

fn start_worker(sounds: &str) -> Result<Worker, JsValue> {
    let address = format!("sound_worker.js?sounds={sounds}");
    let worker = Worker::new(&address)?;
    let heard = Closure::<dyn FnMut(MessageEvent)>::new(|e: MessageEvent| {
        AUDIO.with_borrow_mut(|a| a.heard_from_worker(e.data()));
    });
    worker.set_onmessage(Some(heard.as_ref().unchecked_ref()));
    let failed = Closure::<dyn FnMut()>::new(|| {
        AUDIO.with_borrow_mut(|a| a.problem = Some("their part of the page failed".into()));
    });
    worker.set_onerror(Some(failed.as_ref().unchecked_ref()));
    let timer = Closure::<dyn FnMut()>::new(|| AUDIO.with_borrow_mut(|a| a.fill()));
    if let Some(window) = web_sys::window() {
        let call = timer.as_ref().unchecked_ref();
        window.set_interval_with_callback_and_timeout_and_arguments_0(call, TIMER)?;
    }
    // For as long as the page is there
    heard.forget();
    failed.forget();
    timer.forget();
    Ok(worker)
}

/// Have the worker fetch the instruments' sounds, one of the app's assets.
pub fn load(path: PathBuf) {
    let started = start_worker(&format!("assets/{}", path.display()));
    AUDIO.with_borrow_mut(|a| match started {
        Ok(worker) => a.worker = Some(worker),
        Err(e) => a.problem = Some(text_of(e)),
    });
}

/// Play this from the start, in place of what is being played.
pub fn play(sequence: Sequence) -> Result<(), String> {
    AUDIO.with_borrow_mut(|a| {
        if a.worker.is_some() && a.problem.is_none() && !a.fetched {
            return Err(
                "Nightingale is still fetching its instruments, which are 23 MB. Try \
                        again in a moment."
                    .into(),
            );
        }
        a.handle(Request::Play(sequence))
    })
}

pub fn request(request: Request) {
    AUDIO.with_borrow_mut(|a| {
        // Notes that are entered before there are instruments would all be heard later.
        if a.fetched {
            let _ = a.handle(request);
        }
    });
}

/// Milliseconds since the start of what is being played, or `None` if nothing is.
pub fn position() -> Option<u64> {
    AUDIO.with_borrow(|a| a.output.as_ref()?.position())
}

/// When what was last played began to be heard, on the page's clock. It is only known once it
/// has been made.
pub fn began() -> Option<f64> {
    AUDIO.with_borrow(|a| a.output.as_ref()?.began)
}

/// What the worker calls
mod worker {
    use super::{HEAD, PIECE};
    use nightingale_core::midi::player::{Player, Request};
    use nightingale_core::midi::synth::Sounds;
    use std::cell::RefCell;
    use wasm_bindgen::prelude::wasm_bindgen;

    #[derive(Default)]
    struct Maker {
        sounds: Option<Sounds>,
        player: Option<Player>,
        /// Those from before the player was there, which needs to know the rate
        waiting: Vec<Request>,
        done: u32,
    }

    thread_local! {
        static MAKER: RefCell<Maker> = RefCell::default();
    }

    #[wasm_bindgen]
    pub fn sound_load(data: Vec<u8>) -> Result<(), String> {
        let sounds = Sounds::read(&data)?;
        MAKER.with_borrow_mut(|m| m.sounds = Some(sounds));
        Ok(())
    }

    #[wasm_bindgen]
    pub fn sound_ask(numbers: &[f64]) {
        let Some(request) = Request::from_numbers(numbers) else {
            return;
        };
        MAKER.with_borrow_mut(|m| {
            m.done += 1;
            match &mut m.player {
                Some(player) => player.handle(request),
                None => m.waiting.push(request),
            }
        });
    }

    /// The next piece: what `HEAD` says, then the left side and the right
    #[wasm_bindgen]
    pub fn sound_make(rate: f64) -> Result<Vec<f32>, String> {
        MAKER.with_borrow_mut(|m| {
            if m.player.is_none() {
                let sounds = m.sounds.as_ref().ok_or("There are no sounds.")?;
                let mut player = Player::new(sounds, rate as u32)?;
                m.waiting.drain(..).for_each(|r| player.handle(r));
                m.player = Some(player);
            }
            let player = m.player.as_mut().ok_or("There is no player.")?;
            let position = player.position().map_or(-1.0, |ms| ms as f32);
            let mut samples = [[0.0; 2]; PIECE];
            player.render(&mut samples);
            let quiet = player.position().is_none() && player.is_silent();
            let mut piece = Vec::with_capacity(HEAD + 2 * PIECE);
            piece.extend([m.done as f32, position, quiet as u8 as f32]);
            for side in 0..2 {
                piece.extend(samples.iter().map(|s| s[side]));
            }
            Ok(piece)
        })
    }
}
