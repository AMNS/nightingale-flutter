//! Sound files that the user has, to find the barlines of a score in them: MP3, AAC in MP4, FLAC, WAV and Ogg
//! Vorbis. Browsers read them themselves, see `web/recording.js`.

use symphonia::core::audio::{AudioBufferRef, SampleBuffer};
use symphonia::core::codecs::{DecoderOptions, CODEC_TYPE_NULL};
use symphonia::core::errors::Error;
use symphonia::core::formats::FormatOptions;
use symphonia::core::io::MediaSourceStream;
use symphonia::core::meta::MetadataOptions;
use symphonia::core::probe::Hint;

/// No more than this is read, in minutes.
const LONGEST: u64 = 180;

/// The sound of a file, its channels together, and how many samples a second it has
pub fn read(data: Vec<u8>) -> Result<(Vec<f32>, u32), String> {
    let none = || "There is no sound in this file that can be read.".to_string();
    let stream = MediaSourceStream::new(Box::new(std::io::Cursor::new(data)), Default::default());
    let (formats, tags) = (FormatOptions::default(), MetadataOptions::default());
    let found = symphonia::default::get_probe().format(&Hint::new(), stream, &formats, &tags);
    let mut file = found.map_err(|_| none())?.format;
    let track = file
        .tracks()
        .iter()
        .find(|t| t.codec_params.codec != CODEC_TYPE_NULL);
    let track = track.ok_or_else(none)?;
    let id = track.id;
    let codecs = symphonia::default::get_codecs();
    let decoder = codecs.make(&track.codec_params, &DecoderOptions::default());
    let mut decoder = decoder.map_err(|_| none())?;
    let (mut all, mut rate) = (Vec::new(), 0);
    // Until the end, or where it is damaged
    while let Ok(packet) = file.next_packet() {
        if packet.track_id() != id {
            continue;
        }
        match decoder.decode(&packet) {
            Ok(sound) => rate = add(&sound, &mut all),
            Err(Error::DecodeError(_)) => {}
            Err(_) => break,
        }
        if all.len() as u64 > LONGEST * 60 * rate as u64 {
            return Err(format!("This is longer than {} hours.", LONGEST / 60));
        }
    }
    match all.is_empty() || rate == 0 {
        true => Err(none()),
        false => Ok((all, rate)),
    }
}

fn add(sound: &AudioBufferRef, all: &mut Vec<f32>) -> u32 {
    let spec = *sound.spec();
    let channels = spec.channels.count().max(1);
    let mut samples = SampleBuffer::<f32>::new(sound.capacity() as u64, spec);
    samples.copy_interleaved_ref(sound.clone());
    let frames = samples.samples().chunks_exact(channels);
    all.extend(frames.map(|f| f.iter().sum::<f32>() / channels as f32));
    spec.rate
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Half a second of a tone, in two channels of which one is silent
    fn wav(rate: u32) -> Vec<u8> {
        let count = rate / 2;
        let mut b = Vec::new();
        b.extend(b"RIFF");
        b.extend((36 + count * 4).to_le_bytes());
        b.extend(b"WAVEfmt ");
        b.extend(16u32.to_le_bytes());
        b.extend(1u16.to_le_bytes());
        b.extend(2u16.to_le_bytes());
        b.extend(rate.to_le_bytes());
        b.extend((rate * 4).to_le_bytes());
        b.extend(4u16.to_le_bytes());
        b.extend(16u16.to_le_bytes());
        b.extend(b"data");
        b.extend((count * 4).to_le_bytes());
        for i in 0..count {
            let s = (i as f32 * 440.0 * std::f32::consts::TAU / rate as f32).sin();
            b.extend(((s * 32_000.0) as i16).to_le_bytes());
            b.extend([0, 0]);
        }
        b
    }

    #[test]
    fn sound_is_read() {
        let (sound, rate) = read(wav(32_000)).unwrap();
        assert_eq!((sound.len(), rate), (16_000, 32_000));
        let most = sound.iter().copied().fold(0.0, f32::max);
        assert!((0.47..0.5).contains(&most), "{most}");
        // Cut off, it is as long as it is.
        let mut cut = wav(32_000);
        cut.truncate(20_044);
        assert!(read(cut).is_ok_and(|s| (4000..=5000).contains(&s.0.len())));
        for other in [
            Vec::new(),
            b"Hello".to_vec(),
            vec![0; 5000],
            wav(32_000)[..40].to_vec(),
        ] {
            assert!(read(other).is_err());
        }
    }
}
