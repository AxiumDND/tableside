//! Built-in decoding for audio formats that the primary player cannot open.

use std::fs::File;
use std::io::{BufWriter, Seek, SeekFrom, Write};
use std::path::Path;

use symphonia::core::codecs::audio::well_known::CODEC_ID_OPUS;
use symphonia::core::codecs::audio::AudioDecoderOptions;
use symphonia::core::errors::Error;
use symphonia::core::formats::probe::Hint;
use symphonia::core::formats::{FormatOptions, TrackType};
use symphonia::core::io::MediaSourceStream;
use symphonia::core::meta::MetadataOptions;

enum Codec {
    Standard(Box<dyn symphonia::core::codecs::audio::AudioDecoder>),
    Opus {
        decoder: Box<rusty_opus::OpusDecoder>,
        channels: usize,
        skip: usize,
        gain: f32,
    },
}

struct WavWriter {
    out: BufWriter<File>,
    rate: u32,
    bytes: u32,
    // Linear resampling state for streams whose sample rate changes.
    phase: f64,
}

impl WavWriter {
    fn header(rate: u32, bytes: u32) -> Vec<u8> {
        let mut h = Vec::with_capacity(44);
        h.extend_from_slice(b"RIFF");
        h.extend_from_slice(&(36 + bytes).to_le_bytes());
        h.extend_from_slice(b"WAVEfmt ");
        h.extend_from_slice(&16u32.to_le_bytes());
        h.extend_from_slice(&1u16.to_le_bytes());
        h.extend_from_slice(&2u16.to_le_bytes());
        h.extend_from_slice(&rate.to_le_bytes());
        h.extend_from_slice(&(rate * 4).to_le_bytes());
        h.extend_from_slice(&4u16.to_le_bytes());
        h.extend_from_slice(&16u16.to_le_bytes());
        h.extend_from_slice(b"data");
        h.extend_from_slice(&bytes.to_le_bytes());
        h
    }

    fn frame(&mut self, left: f32, right: f32) -> Result<(), String> {
        if self.bytes > u32::MAX - 44 {
            return Err("The audio file is too long.".into());
        }
        for sample in [left, right] {
            let sample = if sample.is_finite() {
                sample.clamp(-1.0, 1.0)
            } else {
                0.0
            };
            self.out
                .write_all(&((sample * 32767.0) as i16).to_le_bytes())
                .map_err(|e| e.to_string())?;
        }
        self.bytes += 4;
        Ok(())
    }

    fn write(&mut self, samples: &[f32], channels: usize, rate: u32) -> Result<(), String> {
        if channels == 0 || rate == 0 {
            return Err("Invalid audio format.".into());
        }
        let stereo = |frame: &[f32]| -> (f32, f32) {
            match frame.len() {
                1 => (frame[0], frame[0]),
                2 => (frame[0], frame[1]),
                _ => {
                    // Preserve the front channels and mix in the center and surround channels.
                    let center = frame.get(2).copied().unwrap_or(0.0) * 0.707;
                    let mut left = frame[0] + center;
                    let mut right = frame[1] + center;
                    for (i, sample) in frame.iter().enumerate().skip(4) {
                        if i % 2 == 0 {
                            left += sample * 0.707;
                        } else {
                            right += sample * 0.707;
                        }
                    }
                    (left, right)
                }
            }
        };
        for frame in samples.chunks_exact(channels) {
            let (left, right) = stereo(frame);
            if rate == self.rate {
                self.frame(left, right)?;
            } else {
                self.phase += self.rate as f64 / rate as f64;
                while self.phase >= 1.0 {
                    self.frame(left, right)?;
                    self.phase -= 1.0;
                }
            }
        }
        Ok(())
    }
}

pub fn decode_to_wav(path: &Path, output: &Path) -> Result<(), String> {
    let file = File::open(path).map_err(|e| e.to_string())?;
    let stream = MediaSourceStream::new(Box::new(file), Default::default());
    let mut hint = Hint::new();
    if let Some(ext) = path.extension().and_then(|e| e.to_str()) {
        hint.with_extension(&ext.to_ascii_lowercase());
    }
    let mut format = symphonia::default::get_probe()
        .probe(
            &hint,
            stream,
            FormatOptions::default(),
            MetadataOptions::default(),
        )
        .map_err(|e| e.to_string())?;
    let track = format
        .default_track(TrackType::Audio)
        .ok_or_else(|| "The file contains no audio.".to_string())?;
    let track_id = track.id;
    let params = track
        .codec_params
        .as_ref()
        .and_then(|p| p.audio())
        .ok_or_else(|| "The file contains no audio.".to_string())?;
    let mut codec = if params.codec == CODEC_ID_OPUS {
        let header = params.extra_data.as_deref().unwrap_or(&[]);
        let (channels, skip, gain) = if header.len() >= 19 && &header[..8] == b"OpusHead" {
            let channels = header[9] as usize;
            if header[18] != 0 && channels > 2 {
                return Err(
                    "Multichannel Opus audio is not supported by the built-in decoder.".into(),
                );
            }
            let skip = u16::from_le_bytes([header[10], header[11]]) as usize;
            let gain = i16::from_le_bytes([header[16], header[17]]) as f32 / 256.0;
            (channels, skip, 10f32.powf(gain / 20.0))
        } else {
            (
                params.channels.as_ref().map(|c| c.count()).unwrap_or(2),
                track.delay.unwrap_or(0) as usize,
                1.0,
            )
        };
        let decoder =
            rusty_opus::OpusDecoder::new(48_000, channels).map_err(|e| format!("{e:?}"))?;
        Codec::Opus {
            decoder: Box::new(decoder),
            channels,
            skip,
            gain,
        }
    } else {
        Codec::Standard(
            symphonia::default::get_codecs()
                .make_audio_decoder(params, &AudioDecoderOptions::default())
                .map_err(|e| e.to_string())?,
        )
    };

    let mut writer: Option<WavWriter> = None;
    let mut samples: Vec<f32> = Vec::new();
    loop {
        let packet = match format.next_packet() {
            Ok(Some(packet)) => packet,
            Ok(None) => break,
            Err(Error::IoError(e)) if e.kind() == std::io::ErrorKind::UnexpectedEof => break,
            Err(e) => return Err(e.to_string()),
        };
        if packet.track_id != track_id {
            continue;
        }
        let (channels, rate) = match &mut codec {
            Codec::Standard(decoder) => match decoder.decode(&packet) {
                Ok(buffer) => {
                    samples.resize(buffer.samples_interleaved(), 0.0);
                    buffer.copy_to_slice_interleaved(&mut samples[..]);
                    (buffer.spec().channels().count(), buffer.spec().rate())
                }
                Err(Error::DecodeError(_)) => continue,
                Err(e) => return Err(e.to_string()),
            },
            Codec::Opus {
                decoder,
                channels,
                skip,
                gain,
            } => {
                if packet.data.is_empty() {
                    continue;
                }
                samples.resize(5760 * *channels, 0.0);
                let frames = decoder
                    .decode(&packet.data, 5760, &mut samples)
                    .map_err(|e| format!("{e:?}"))?;
                samples.truncate(frames * *channels);
                let discard = (*skip).min(frames);
                samples.drain(..discard * *channels);
                *skip -= discard;
                if (*gain - 1.0).abs() > f32::EPSILON {
                    for sample in &mut samples {
                        *sample *= *gain;
                    }
                }
                (*channels, 48_000)
            }
        };
        if samples.is_empty() {
            continue;
        }
        if writer.is_none() {
            let mut out = BufWriter::new(File::create(output).map_err(|e| e.to_string())?);
            out.write_all(&WavWriter::header(rate, 0))
                .map_err(|e| e.to_string())?;
            writer = Some(WavWriter {
                out,
                rate,
                bytes: 0,
                phase: 0.0,
            });
        }
        writer.as_mut().unwrap().write(&samples, channels, rate)?;
    }
    let mut writer = writer.ok_or_else(|| "Could not decode the audio.".to_string())?;
    writer.out.flush().map_err(|e| e.to_string())?;
    writer
        .out
        .seek(SeekFrom::Start(0))
        .map_err(|e| e.to_string())?;
    writer
        .out
        .write_all(&WavWriter::header(writer.rate, writer.bytes))
        .map_err(|e| e.to_string())?;
    writer.out.flush().map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use rodio::Source;

    #[test]
    fn decodes_webm_opus_and_alac_without_external_tools() {
        let fixtures: [(&str, &[u8]); 4] = [
            ("opus.webm", include_bytes!("../tests/fixtures/opus.webm")),
            (
                "vorbis.webm",
                include_bytes!("../tests/fixtures/vorbis.webm"),
            ),
            ("opus.ogg", include_bytes!("../tests/fixtures/opus.ogg")),
            ("alac.m4a", include_bytes!("../tests/fixtures/alac.m4a")),
        ];
        for (name, bytes) in fixtures {
            let input = std::env::temp_dir()
                .join(format!("tableside-decode-{}-{name}", std::process::id()));
            std::fs::write(&input, bytes).unwrap();
            let output = input.with_file_name(format!(
                "tableside-decode-{}-{name}.wav",
                std::process::id()
            ));
            let result = decode_to_wav(&input, &output);
            let _ = std::fs::remove_file(&input);
            result.unwrap_or_else(|e| panic!("{name}: {e}"));
            let decoder = super::super::open_decoder(&output).unwrap();
            let duration = decoder.total_duration().unwrap();
            assert!(
                duration.as_secs_f32() > 0.3 && duration.as_secs_f32() < 0.5,
                "{name}: {duration:?}"
            );
            let samples: Vec<i16> = decoder.collect();
            assert!(samples.iter().any(|s| s.unsigned_abs() > 100), "{name}");
            let _ = std::fs::remove_file(output);
        }
    }

    #[test]
    fn rejects_invalid_audio() {
        let input =
            std::env::temp_dir().join(format!("tableside-invalid-{}.webm", std::process::id()));
        let output = input.with_extension("wav");
        std::fs::write(&input, b"invalid audio").unwrap();
        assert!(decode_to_wav(&input, &output).is_err());
        let _ = std::fs::remove_file(input);
        let _ = std::fs::remove_file(output);
    }
}
