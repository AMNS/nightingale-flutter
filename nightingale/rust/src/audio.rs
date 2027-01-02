//! Sends what `nightingale_core::midi::player` plays to the speakers, the same way on
//! every system.
//!
//! The output is opened when there is something to hear and closed again after a while,
//! so it follows a change of speakers, and an idle score doesn't keep the computer awake.
//! Without any, everything but the sound still works.

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{FromSample, SizedSample, Stream, StreamConfig};
use nightingale_core::midi::player::{Player, Request, Sequence};
use nightingale_core::midi::synth::Sounds;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::SeqCst};
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// How long the output stays open with nothing to play.
const IDLE: Duration = Duration::from_secs(20);

/// What the output says about itself.
#[derive(Default)]
struct Shared {
    /// Number of the performance that is being played, how far it is in milliseconds,
    /// and the number of the last one that has ended.
    playing: AtomicU64,
    position: AtomicU64,
    ended: AtomicU64,
    silent: AtomicBool,
    broken: AtomicBool,
}

type Reply = Sender<Result<(), String>>;

enum Message {
    /// Read the instruments' sounds.
    Load(PathBuf),
    /// Play the performance with this number.
    Play(u64, Sequence, Reply),
    Do(Request),
}

struct Audio {
    messages: Sender<Message>,
    shared: Arc<Shared>,
    /// Number of the last performance asked for.
    last: u64,
}

static AUDIO: Mutex<Option<Audio>> = Mutex::new(None);

fn with_audio<T>(action: impl FnOnce(&mut Audio) -> T) -> T {
    let mut audio = AUDIO.lock().unwrap_or_else(|e| e.into_inner());
    action(audio.get_or_insert_with(|| {
        let (messages, received) = channel();
        let shared = Arc::new(Shared::default());
        let for_thread = shared.clone();
        std::thread::spawn(move || run(received, for_thread));
        Audio {
            messages,
            shared,
            last: 0,
        }
    }))
}

/// Read the instruments' sounds from this file, which takes about a second.
pub fn load(path: PathBuf) {
    // If the thread is gone there is nothing to hear.
    let _ = with_audio(|a| a.messages.send(Message::Load(path)));
}

/// Play this from the start, in place of what is being played.
pub fn play(sequence: Sequence) -> Result<(), String> {
    let (reply, answer) = channel();
    let sent = with_audio(|a| {
        a.last += 1;
        a.messages.send(Message::Play(a.last, sequence, reply))
    });
    let failed = || "Nightingale can't play: its sound has stopped working.".to_string();
    sent.map_err(|_| failed())?;
    answer.recv().map_err(|_| failed())?
}

/// As in audio_web.rs, like the next three. Here the instruments are always there.
pub fn fetch_early() {}

pub fn prepare() -> Result<(), String> {
    Ok(())
}

pub fn waiting() -> Option<i32> {
    None
}

pub fn problem() -> Option<String> {
    None
}

pub fn request(request: Request) {
    with_audio(|a| {
        if matches!(request, Request::Stop) {
            a.shared.ended.fetch_max(a.last, SeqCst);
        }
        // If the thread is gone there is nothing to hear.
        let _ = a.messages.send(Message::Do(request));
    });
}

/// Milliseconds since the start of what is being played, or `None` if nothing is.
pub fn position() -> Option<u64> {
    with_audio(|a| {
        if a.shared.ended.load(SeqCst) >= a.last {
            return None;
        }
        let begun = a.shared.playing.load(SeqCst) == a.last;
        Some(if begun {
            a.shared.position.load(SeqCst)
        } else {
            0
        })
    })
}

/// An open output, and where to send it what to play.
struct Output {
    _stream: Stream,
    requests: Sender<(u64, Request)>,
}

/// The stream can't leave the thread it was made on, so this one keeps it.
fn run(messages: Receiver<Message>, shared: Arc<Shared>) {
    let mut output: Option<Output> = None;
    let mut last_used = Instant::now();
    let mut sounds = Err("it doesn't know where its instruments are.".to_string());
    loop {
        let message = match &output {
            None => messages.recv().map_err(|_| RecvTimeoutError::Disconnected),
            Some(_) => messages.recv_timeout(Duration::from_millis(250)),
        };
        if shared.broken.swap(false, SeqCst) {
            output = None;
            shared.ended.store(shared.playing.load(SeqCst), SeqCst);
        }
        let (number, request, reply) = match message {
            Ok(Message::Load(path)) => {
                sounds = Sounds::load(&path).map_err(|e| {
                    format!(
                        "its instruments can't be read from “{}”: {e}",
                        path.display()
                    )
                });
                continue;
            }
            Ok(Message::Play(n, sequence, reply)) => (n, Request::Play(sequence), Some(reply)),
            Ok(Message::Do(request)) => (0, request, None),
            Err(RecvTimeoutError::Timeout) => {
                if !shared.silent.load(SeqCst) {
                    last_used = Instant::now();
                } else if last_used.elapsed() > IDLE {
                    output = None;
                }
                continue;
            }
            Err(RecvTimeoutError::Disconnected) => return,
        };
        last_used = Instant::now();
        let quiet = matches!(
            request,
            Request::Stop | Request::Feedback(None) | Request::Thru(_, None)
        );
        if output.is_none() && !quiet {
            shared.silent.store(false, SeqCst);
            let opened = sounds.as_ref().map_err(String::clone);
            match opened.and_then(|s| open(s, &shared)) {
                Ok(new) => output = Some(new),
                Err(e) => {
                    shared.ended.fetch_max(number, SeqCst);
                    eprintln!("[Nightingale] No sound: {e}");
                    if let Some(reply) = reply {
                        let _ = reply.send(Err(format!("Nightingale can't play: {e}")));
                    }
                    continue;
                }
            }
        }
        if let Some(output) = &output {
            let _ = output.requests.send((number, request));
        }
        if let Some(reply) = reply {
            let _ = reply.send(Ok(()));
        }
    }
}

fn open(sounds: &Sounds, shared: &Arc<Shared>) -> Result<Output, String> {
    let device = cpal::default_host().default_output_device();
    let device = device.ok_or("there is nothing to play sound on.")?;
    let config = device.default_output_config().map_err(|e| e.to_string())?;
    let format = config.sample_format();
    let config = StreamConfig::from(config);
    let player = Player::new(sounds, config.sample_rate.0)?;
    let (requests, received) = channel();
    let shared = shared.clone();
    let stream = match format {
        cpal::SampleFormat::F32 => build::<f32>(&device, &config, player, received, shared),
        cpal::SampleFormat::F64 => build::<f64>(&device, &config, player, received, shared),
        cpal::SampleFormat::I32 => build::<i32>(&device, &config, player, received, shared),
        cpal::SampleFormat::I16 => build::<i16>(&device, &config, player, received, shared),
        cpal::SampleFormat::U16 => build::<u16>(&device, &config, player, received, shared),
        cpal::SampleFormat::U8 => build::<u8>(&device, &config, player, received, shared),
        other => return Err(format!("the speakers want samples as {other}.")),
    };
    let stream = stream.map_err(|e| e.to_string())?;
    stream.play().map_err(|e| e.to_string())?;
    Ok(Output {
        _stream: stream,
        requests,
    })
}

fn build<T: SizedSample + FromSample<f32>>(
    device: &cpal::Device,
    config: &StreamConfig,
    mut player: Player,
    requests: Receiver<(u64, Request)>,
    shared: Arc<Shared>,
) -> Result<Stream, cpal::BuildStreamError> {
    let channels = config.channels.max(1) as usize;
    let mut number = 0;
    // Left and right
    let mut samples = vec![[0.0f32; 2]; 8192];
    let for_errors = shared.clone();
    device.build_output_stream(
        config,
        move |out: &mut [T], _| {
            while let Ok((n, request)) = requests.try_recv() {
                if matches!(request, Request::Play(_)) {
                    number = n;
                }
                player.handle(request);
            }
            for out in out.chunks_mut(samples.len() * channels) {
                let samples = &mut samples[..out.len() / channels];
                player.render(samples);
                for (frame, [left, right]) in out.chunks_mut(channels).zip(samples) {
                    match frame {
                        [one] => *one = T::from_sample((*left + *right) / 2.0),
                        [l, r, others @ ..] => {
                            *l = T::from_sample(*left);
                            *r = T::from_sample(*right);
                            others.fill(T::from_sample(0.0));
                        }
                        [] => {}
                    }
                }
            }
            match player.position() {
                Some(ms) => {
                    shared.position.store(ms as u64, SeqCst);
                    shared.playing.store(number, SeqCst);
                }
                None => {
                    shared.ended.fetch_max(number, SeqCst);
                }
            }
            shared.silent.store(player.is_silent(), SeqCst);
        },
        move |e| {
            eprintln!("[Nightingale] Sound: {e}");
            if matches!(e, cpal::StreamError::DeviceNotAvailable) {
                for_errors.broken.store(true, SeqCst);
            }
        },
        None,
    )
}
