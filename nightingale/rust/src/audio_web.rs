//! Sends what `nightingale_core::midi::player` plays to a browser's Web Audio. See audio.rs.
//!
//! There is only one thread, so a timer makes the sound a little ahead, in short pieces that
//! the browser plays one after the other.

use nightingale_core::midi::player::{Player, Request, Sequence};
use nightingale_core::midi::synth::Sounds;
use std::cell::RefCell;
use std::collections::VecDeque;
use std::path::PathBuf;
use wasm_bindgen::closure::Closure;
use wasm_bindgen::{JsCast, JsValue};
use web_sys::{AudioBufferSourceNode, AudioContext};

/// Samples in a piece
const PIECE: usize = 1024;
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
    player: Player,
    pieces: VecDeque<Piece>,
    _timer: Closure<dyn FnMut()>,
}

#[derive(Default)]
struct Audio {
    instruments: Option<PathBuf>,
    output: Option<Output>,
}

thread_local! {
    static AUDIO: RefCell<Audio> = RefCell::default();
}

fn text_of(error: JsValue) -> String {
    format!("the browser says {error:?}")
}

impl Output {
    fn open(instruments: &PathBuf) -> Result<Self, String> {
        let sounds = Sounds::load(instruments)?;
        let context = AudioContext::new().map_err(text_of)?;
        let player = Player::new(&sounds, context.sample_rate() as u32)?;
        let timer = Closure::<dyn FnMut()>::new(|| {
            AUDIO.with_borrow_mut(|a| {
                if let Some(output) = &mut a.output {
                    output.fill();
                }
            })
        });
        let window = web_sys::window().ok_or("there is no window.")?;
        let call = timer.as_ref().unchecked_ref();
        window
            .set_interval_with_callback_and_timeout_and_arguments_0(call, TIMER)
            .map_err(text_of)?;
        Ok(Self {
            context,
            player,
            pieces: VecDeque::new(),
            _timer: timer,
        })
    }

    /// Make as much sound as should be ready.
    fn fill(&mut self) {
        let now = self.context.current_time();
        while self.pieces.front().is_some_and(|p| p.end < now) {
            self.pieces.pop_front();
        }
        loop {
            let playing = self.player.position().is_some();
            if !playing && self.player.is_silent() {
                return;
            }
            let ahead = if playing { AHEAD_PLAYING } else { AHEAD };
            // A bit later when it begins, or it would already be too late
            let start = self.pieces.back().map_or(now + 0.02, |p| p.end.max(now));
            if start > now + ahead {
                return;
            }
            if self.add(start).is_err() {
                return;
            }
        }
    }

    fn add(&mut self, start: f64) -> Result<(), JsValue> {
        let position = self.player.position();
        let mut samples = [[0.0; 2]; PIECE];
        self.player.render(&mut samples);
        let rate = self.context.sample_rate();
        let buffer = self.context.create_buffer(2, PIECE as u32, rate)?;
        for side in 0..2 {
            let one: Vec<f32> = samples.iter().map(|s| s[side]).collect();
            buffer.copy_to_channel(&one, side as i32)?;
        }
        let node = self.context.create_buffer_source()?;
        node.set_buffer(Some(&buffer));
        node.connect_with_audio_node(&self.context.destination())?;
        node.start_with_when(start)?;
        self.pieces.push_back(Piece {
            start,
            end: start + PIECE as f64 / rate as f64,
            position,
            node,
        });
        Ok(())
    }

    /// Take back what hasn't been heard.
    fn hush(&mut self) {
        for piece in self.pieces.drain(..) {
            #[allow(deprecated)] // The new one is of a class that this one is not cast to.
            let _ = piece.node.stop();
        }
    }

    fn handle(&mut self, request: Request) {
        if matches!(request, Request::Play(_) | Request::Stop) {
            self.hush();
        }
        self.player.handle(request);
        // Browsers keep pages quiet until the user does something.
        let _ = self.context.resume();
        self.fill();
    }

    fn position(&self) -> Option<u64> {
        let now = self.context.current_time();
        let heard = self.pieces.iter().find(|p| now < p.end);
        match heard {
            Some(p) => {
                let since = (now - p.start).max(0.0) * 1000.0;
                p.position.map(|ms| (ms + since) as u64)
            }
            None => self.player.position().map(|ms| ms as u64),
        }
    }
}

/// Say where the instruments' sounds are. They are read when there is something to play.
pub fn load(path: PathBuf) {
    AUDIO.with_borrow_mut(|a| a.instruments = Some(path));
}

/// Play this from the start, in place of what is being played.
pub fn play(sequence: Sequence) -> Result<(), String> {
    AUDIO.with_borrow_mut(|a| {
        if a.output.is_none() {
            let instruments = a.instruments.as_ref();
            let instruments = instruments
                .ok_or("Nightingale is still fetching its instruments. Try again in a moment.")?;
            let opened = Output::open(instruments);
            a.output = Some(opened.map_err(|e| format!("Nightingale can't play: {e}"))?);
        }
        if let Some(output) = &mut a.output {
            output.handle(Request::Play(sequence));
        }
        Ok(())
    })
}

pub fn request(request: Request) {
    AUDIO.with_borrow_mut(|a| {
        // Reading the instruments takes a while, in which nothing else goes on. Notes that
        // are entered are not worth that, so they are heard after something was played.
        if let Some(output) = &mut a.output {
            output.handle(request);
        }
    });
}

/// Milliseconds since the start of what is being played, or `None` if nothing is.
pub fn position() -> Option<u64> {
    AUDIO.with_borrow(|a| a.output.as_ref()?.position())
}
