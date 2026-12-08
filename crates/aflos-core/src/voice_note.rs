//! Voice notes: the mic recorded into an Ogg Opus file (what chat apps send
//! as voice messages), with its length and a waveform to draw.

use std::sync::{Arc, Mutex};

use crate::audio::{self, CaptureHandle, FRAME_SAMPLES, SAMPLE_RATE};

/// Samples the encoder holds back at the start (Opus's usual lookahead).
const PRE_SKIP: u16 = 312;

/// A recording in progress: the mic's 20 ms frames, gathered until
/// [`Recorder::finish`].
pub struct Recorder {
    capture: Option<CaptureHandle>,
    samples: Arc<Mutex<Vec<i16>>>,
    gather: Option<std::thread::JoinHandle<()>>,
}

/// A finished voice note.
pub struct VoiceNote {
    pub ogg: Vec<u8>,
    pub duration_ms: u64,
    /// Up to 256 loudness values, 0-255, over its length.
    pub waveform: Vec<u8>,
}

impl Recorder {
    /// Starts recording from `device` (the system's default when `None`).
    pub fn start(device: Option<String>) -> Result<Self, String> {
        let (capture, mut frames) = audio::start_capture(device)?;
        let samples = Arc::new(Mutex::new(Vec::new()));
        let into = samples.clone();
        let gather = std::thread::spawn(move || {
            while let Some(frame) = frames.blocking_recv() {
                if let Ok(mut all) = into.lock() {
                    all.extend_from_slice(&frame);
                }
            }
        });
        Ok(Self { capture: Some(capture), samples, gather: Some(gather) })
    }

    /// Stops and encodes it.
    pub fn finish(mut self) -> Result<VoiceNote, String> {
        drop(self.capture.take());
        if let Some(g) = self.gather.take() {
            let _ = g.join();
        }
        let samples = std::mem::take(&mut *self.samples.lock().map_err(|_| "recording lost")?);
        encode(&samples)
    }
}

/// 48 kHz mono samples as an Ogg Opus voice note.
pub fn encode(samples: &[i16]) -> Result<VoiceNote, String> {
    if samples.len() < FRAME_SAMPLES * 10 {
        return Err("too short".into());
    }
    let mut encoder = opus::Encoder::new(SAMPLE_RATE, opus::Channels::Mono, opus::Application::Voip).map_err(|e| e.to_string())?;
    let mut packets = Vec::new();
    let mut buf = [0u8; 4000];
    for frame in samples.chunks(FRAME_SAMPLES) {
        let mut whole = frame.to_vec();
        whole.resize(FRAME_SAMPLES, 0);
        let n = encoder.encode(&whole, &mut buf).map_err(|e| e.to_string())?;
        packets.push(buf[..n].to_vec());
    }
    Ok(VoiceNote {
        ogg: ogg_opus(&packets),
        duration_ms: samples.len() as u64 * 1000 / u64::from(SAMPLE_RATE),
        waveform: waveform(samples),
    })
}

/// Loudness over the note's length: RMS of each of (up to) 256 slices,
/// scaled so the loudest is 255.
fn waveform(samples: &[i16]) -> Vec<u8> {
    let slices = samples.len().clamp(1, 256);
    let size = samples.len().div_ceil(slices);
    let rms: Vec<f32> = samples
        .chunks(size)
        .map(|c| (c.iter().map(|&s| f32::from(s).powi(2)).sum::<f32>() / c.len() as f32).sqrt())
        .collect();
    let top = rms.iter().copied().fold(1.0, f32::max);
    rms.iter().map(|r| (r / top * 255.0) as u8).collect()
}

/// Opus packets (20 ms each) in an Ogg container: the OpusHead and
/// OpusTags pages, then the audio, 50 packets (one second) a page.
fn ogg_opus(packets: &[Vec<u8>]) -> Vec<u8> {
    const SERIAL: u32 = 0x4166_6c6f;
    let mut head = b"OpusHead".to_vec();
    head.push(1); // version
    head.push(1); // channels
    head.extend_from_slice(&PRE_SKIP.to_le_bytes());
    head.extend_from_slice(&SAMPLE_RATE.to_le_bytes());
    head.extend_from_slice(&0i16.to_le_bytes()); // gain
    head.push(0); // mapping family
    let mut tags = b"OpusTags".to_vec();
    let vendor = b"aflos";
    tags.extend_from_slice(&(vendor.len() as u32).to_le_bytes());
    tags.extend_from_slice(vendor);
    tags.extend_from_slice(&0u32.to_le_bytes());

    let mut out = Vec::new();
    page(&mut out, SERIAL, 0, 0x02, 0, &[&head]);
    page(&mut out, SERIAL, 1, 0x00, 0, &[&tags]);
    let chunks: Vec<&[Vec<u8>]> = packets.chunks(50).collect();
    let mut granule = u64::from(PRE_SKIP);
    for (i, chunk) in chunks.iter().enumerate() {
        granule += (chunk.len() * FRAME_SAMPLES) as u64;
        let last = i + 1 == chunks.len();
        let refs: Vec<&[u8]> = chunk.iter().map(Vec::as_slice).collect();
        page(&mut out, SERIAL, 2 + i as u32, if last { 0x04 } else { 0x00 }, granule, &refs);
    }
    out
}

/// One Ogg page holding whole `packets` (laced into 255-byte segments).
fn page(out: &mut Vec<u8>, serial: u32, seq: u32, flags: u8, granule: u64, packets: &[&[u8]]) {
    let mut lacing = Vec::new();
    for p in packets {
        lacing.extend(std::iter::repeat_n(255u8, p.len() / 255));
        lacing.push((p.len() % 255) as u8);
    }
    let start = out.len();
    out.extend_from_slice(b"OggS");
    out.push(0);
    out.push(flags);
    out.extend_from_slice(&granule.to_le_bytes());
    out.extend_from_slice(&serial.to_le_bytes());
    out.extend_from_slice(&seq.to_le_bytes());
    out.extend_from_slice(&[0; 4]); // CRC, filled below
    out.push(lacing.len() as u8);
    out.extend_from_slice(&lacing);
    for p in packets {
        out.extend_from_slice(p);
    }
    let crc = crc32(&out[start..]);
    out[start + 22..start + 26].copy_from_slice(&crc.to_le_bytes());
}

/// An Ogg Opus file as 48 kHz mono samples (a stereo one mixed down), its
/// start's pre-skip dropped. Pages aren't CRC-checked: the file came sealed.
pub fn decode(ogg: &[u8]) -> Result<Vec<i16>, String> {
    // The packets, joined across pages (a lacing value under 255 ends one).
    let mut packets: Vec<Vec<u8>> = Vec::new();
    let mut open = false;
    let mut at = 0;
    while at + 27 <= ogg.len() {
        if &ogg[at..at + 4] != b"OggS" {
            return Err("not an Ogg file".into());
        }
        let segs = ogg[at + 26] as usize;
        let lacing = ogg.get(at + 27..at + 27 + segs).ok_or("cut short")?;
        let mut body = at + 27 + segs;
        for &len in lacing {
            let part = ogg.get(body..body + len as usize).ok_or("cut short")?;
            match packets.last_mut() {
                Some(last) if open => last.extend_from_slice(part),
                _ => packets.push(part.to_vec()),
            }
            open = len == 255;
            body += len as usize;
        }
        at = body;
    }
    let head = packets.first().filter(|h| h.starts_with(b"OpusHead") && h.len() >= 12).ok_or("not an Opus file")?;
    let skip = usize::from(u16::from_le_bytes([head[10], head[11]]));
    let mut decoder = opus::Decoder::new(SAMPLE_RATE, opus::Channels::Mono).map_err(|e| e.to_string())?;
    let mut out = Vec::new();
    let mut buf = vec![0i16; 5760]; // 120 ms, Opus's longest packet
    for packet in packets.iter().skip(2) {
        let n = decoder.decode(packet, &mut buf, false).map_err(|e| e.to_string())?;
        out.extend_from_slice(&buf[..n]);
    }
    out.drain(..skip.min(out.len()));
    Ok(out)
}

/// Ogg's CRC-32 (polynomial 0x04c11db7, not reflected, no final xor).
fn crc32(data: &[u8]) -> u32 {
    let mut crc = 0u32;
    for &b in data {
        crc ^= u32::from(b) << 24;
        for _ in 0..8 {
            crc = if crc & 0x8000_0000 != 0 { (crc << 1) ^ 0x04c1_1db7 } else { crc << 1 };
        }
    }
    crc
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_second_of_tone_makes_an_ogg_opus_note() {
        let samples: Vec<i16> = (0..SAMPLE_RATE as usize).map(|i| ((i as f32 * 0.05).sin() * 8000.0) as i16).collect();
        let note = encode(&samples).unwrap();
        assert!(note.ogg.starts_with(b"OggS"));
        assert!(note.ogg.windows(8).any(|w| w == b"OpusHead"));
        assert_eq!(note.duration_ms, 1000);
        assert!(!note.waveform.is_empty() && note.waveform.len() <= 256);
        // Every page's CRC checks out.
        let mut at = 0;
        while at < note.ogg.len() {
            let segs = note.ogg[at + 26] as usize;
            let len = 27 + segs + note.ogg[at + 27..at + 27 + segs].iter().map(|&s| s as usize).sum::<usize>();
            let mut page = note.ogg[at..at + len].to_vec();
            let crc = u32::from_le_bytes(page[22..26].try_into().unwrap());
            page[22..26].fill(0);
            assert_eq!(crc32(&page), crc);
            at += len;
        }
        // And back: as long as it was, near enough (whole frames).
        let back = decode(&note.ogg).unwrap();
        assert!(back.len().abs_diff(samples.len()) <= FRAME_SAMPLES, "{}", back.len());
        // CRC-32/POSIX's check value (0x765e7680) without its final xor.
        assert_eq!(crc32(b"123456789"), 0x89a1_897f);
    }
}
