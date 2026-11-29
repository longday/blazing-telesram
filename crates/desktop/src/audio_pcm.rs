//! Voice playback off macOS: Ogg Opus to PCM, the transport bookkeeping and the `rodio` output.
//!
//! Design D8 of `add-cross-platform-support`. `ogg` reads the pages and `ropus` decodes every
//! packet; what is written here is the container bookkeeping of RFC 7845, because a bare decode
//! loop is wrong against Core Audio (research R5: +48 frames in 7 of 17 files, +4368 in one):
//!
//! - `OpusHead` (§5.1): major version 0 only, 1 or 2 channels with mapping family 0 only,
//!   the pre-skip, the output gain.
//! - The first `pre_skip` decoded frames are dropped (§4.2) and the output gain goes into the
//!   decoder (`set_gain` takes the header's Q7.8 value as it is).
//! - The granule position `G` of the last page ends the stream (§4.4): the length is
//!   `G - pre_skip` frames and the buffer is cut to it. A last page with no position (`-1`), or
//!   `G < pre_skip`, leaves the decoded count minus the pre-skip; a file that decodes to fewer
//!   frames than `G - pre_skip` keeps the decoded count.
//! - A second logical stream (a chained file) is not played.
//!
//! The playback (`Playback`) is what play, pause, position and the end mean, read from the
//! output's own player through the `Sound` trait, so it is tested without a sound device. The
//! output (`Device`, not compiled on macOS, which has `audio.rs`) plays the buffer through
//! `rodio` 0.23 and `cpal`. Nothing here logs.

#[cfg(not(target_os = "macos"))]
use crate::player::AudioOutput;
use crate::player::OpenError;
use ogg::{OggReadError, PacketReader};
#[cfg(not(target_os = "macos"))]
use rodio::{
    ChannelCount, DeviceSinkBuilder, DeviceSinkError, MixerDeviceSink, Player, Sample, SampleRate,
    buffer::SamplesBuffer,
};
use ropus::{Channels, DecodeMode, Decoder};
use std::io::{Cursor, ErrorKind};
#[cfg(not(target_os = "macos"))]
use std::path::Path;
use std::time::Duration;

/// Every Ogg Opus stream decodes at 48 kHz (RFC 7845 §5.1: the header's rate is informational).
pub const RATE: u32 = 48_000;

/// The longest frame an Opus packet holds, in frames per channel (120 ms).
const MAX_FRAME: usize = 5_760;

/// Decoded audio: interleaved 16-bit samples at `RATE`.
#[derive(Debug, PartialEq, Eq)]
pub struct Pcm {
    channels: u16,
    samples: Vec<i16>,
}

impl Pcm {
    pub fn channels(&self) -> u16 {
        self.channels
    }

    pub fn samples(&self) -> &[i16] {
        &self.samples
    }

    /// Frames per channel; never 0 for a value `decode` returned.
    pub fn frames(&self) -> usize {
        self.samples.len() / usize::from(self.channels)
    }

    /// The length the player shows: the frame count over `RATE`.
    pub fn duration(&self) -> Duration {
        Duration::from_nanos(self.frames() as u64 * 1_000_000_000 / u64::from(RATE))
    }
}

/// What `OpusHead` says that the decoder needs.
struct Head {
    channels: u16,
    pre_skip: usize,
    gain_q8: i32,
}

impl Head {
    fn parse(packet: &[u8]) -> Option<Head> {
        if packet.len() < 19 || &packet[..8] != b"OpusHead" {
            return None;
        }
        let (version, channels, mapping) = (packet[8], packet[9], packet[18]);
        // Version 1 is current; a major version above 0 is not ours to read.
        if version >> 4 != 0 || !(1..=2).contains(&channels) || mapping != 0 {
            return None;
        }
        Some(Head {
            channels: u16::from(channels),
            pre_skip: usize::from(u16::from_le_bytes([packet[10], packet[11]])),
            gain_q8: i32::from(i16::from_le_bytes([packet[16], packet[17]])),
        })
    }
}

/// Reads a file and decodes it. A file that cannot be read is `Io`; one that is not Ogg Opus, is
/// cut short, is chained, or has no frames is `Unsupported`.
pub fn decode_file(path: &std::path::Path) -> Result<Pcm, OpenError> {
    let bytes = std::fs::read(path).map_err(|_| OpenError::Io)?;
    decode(&bytes)
}

pub fn decode(bytes: &[u8]) -> Result<Pcm, OpenError> {
    let mut reader = PacketReader::new(Cursor::new(bytes));
    let head = next(&mut reader)?.ok_or(OpenError::Unsupported)?;
    let serial = head.stream_serial();
    let head = Head::parse(&head.data).ok_or(OpenError::Unsupported)?;
    let tags = next(&mut reader)?.ok_or(OpenError::Unsupported)?;
    if tags.stream_serial() != serial || !tags.data.starts_with(b"OpusTags") {
        return Err(OpenError::Unsupported);
    }

    let channels = if head.channels == 1 {
        Channels::Mono
    } else {
        Channels::Stereo
    };
    let mut decoder = Decoder::new(RATE, channels).map_err(|_| OpenError::Unsupported)?;
    decoder
        .set_gain(head.gain_q8)
        .map_err(|_| OpenError::Unsupported)?;

    let width = usize::from(head.channels);
    let mut frame = vec![0i16; MAX_FRAME * width];
    let mut decoded: Vec<i16> = Vec::new();
    let mut last_granule = None;
    while let Some(packet) = next(&mut reader)? {
        if packet.stream_serial() != serial {
            return Err(OpenError::Unsupported);
        }
        // An empty packet would make the decoder conceal a whole frame that is not in the file.
        if packet.data.is_empty() {
            continue;
        }
        let n = decoder
            .decode(&packet.data, &mut frame, DecodeMode::Normal)
            .map_err(|_| OpenError::Unsupported)?;
        decoded.extend_from_slice(&frame[..n * width]);
        last_granule = Some(packet.absgp_page());
    }

    let after_skip = (decoded.len() / width).saturating_sub(head.pre_skip);
    let frames = match last_granule {
        // `u64::MAX` is the "no packet ends on this page" position, -1.
        Some(g) if g != u64::MAX && g >= head.pre_skip as u64 => {
            usize::try_from(g - head.pre_skip as u64)
                .unwrap_or(usize::MAX)
                .min(after_skip)
        }
        _ => after_skip,
    };
    if frames == 0 {
        return Err(OpenError::Unsupported);
    }
    let start = head.pre_skip * width;
    decoded.truncate(start + frames * width);
    decoded.drain(..start);
    Ok(Pcm {
        channels: head.channels,
        samples: decoded,
    })
}

/// The next packet. A cut-off file is `Unsupported`; a failing read of the bytes is `Io`.
fn next(reader: &mut PacketReader<Cursor<&[u8]>>) -> Result<Option<ogg::Packet>, OpenError> {
    reader.read_packet().map_err(|error| match error {
        OggReadError::ReadError(e) if e.kind() != ErrorKind::UnexpectedEof => OpenError::Io,
        _ => OpenError::Unsupported,
    })
}

/// The part of a `rodio::Player` that the playback reads and drives; a seam so that the rules
/// below run without a sound device.
pub trait Sound {
    /// How far the output has played, as the player counts it.
    fn position(&self) -> Duration;
    /// Nothing is left to play: the whole buffer has been handed to the output.
    fn empty(&self) -> bool;
    fn pause(&self);
    fn resume(&self);
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Run {
    Ready,
    Playing,
    Paused,
    Ended,
}

/// One decoded file being played: what `play`, `pause`, `stop`, `position` and `finished` mean,
/// read from the sound and never from a clock. A clock would start before the buffer is queued
/// and would end the file while its tail is still being played.
pub struct Playback<S> {
    length: Duration,
    sound: Option<S>,
    run: Run,
}

impl<S: Sound> Playback<S> {
    pub fn new(length: Duration) -> Playback<S> {
        Playback {
            length,
            sound: None,
            run: Run::Ready,
        }
    }

    /// Plays on. `start` makes the sound of a start from frame 0; it runs when nothing was
    /// started yet or the end was reached (the earlier sound, if any, is dropped), and not when
    /// the file is playing or paused. If `start` fails the state stays as it was.
    pub fn play(&mut self, start: impl FnOnce() -> Result<S, OpenError>) -> Result<(), OpenError> {
        match self.current() {
            Run::Playing => {}
            Run::Paused => {
                if let Some(sound) = &self.sound {
                    sound.resume();
                }
                self.run = Run::Playing;
            }
            Run::Ready | Run::Ended => {
                self.sound = Some(start()?);
                self.run = Run::Playing;
            }
        }
        Ok(())
    }

    pub fn pause(&mut self) {
        self.run = match self.current() {
            Run::Playing => {
                if let Some(sound) = &self.sound {
                    sound.pause();
                }
                Run::Paused
            }
            other => other,
        };
    }

    /// Drops the sound; the position is 0 and the file is not finished.
    pub fn stop(&mut self) {
        self.sound = None;
        self.run = Run::Ready;
    }

    /// The player's position, never past the length; the length once the end was reached.
    pub fn position(&self) -> Duration {
        match (self.current(), &self.sound) {
            (Run::Ended, _) => self.length,
            (Run::Playing | Run::Paused, Some(sound)) => sound.position().min(self.length),
            _ => Duration::ZERO,
        }
    }

    /// True once the sound is empty after `play`, until `stop` or the next `play`.
    pub fn finished(&self) -> bool {
        self.current() == Run::Ended
    }

    /// `Playing` or `Paused` has become `Ended` when the sound has nothing left. `pause` is only
    /// a flag on the player: the queue can drain just before it takes effect, so a paused sound
    /// can be empty too, and resuming it would play nothing.
    fn current(&self) -> Run {
        match (&self.run, &self.sound) {
            (Run::Playing | Run::Paused, Some(sound)) if sound.empty() => Run::Ended,
            (Run::Playing | Run::Paused, None) => Run::Ended,
            (run, _) => *run,
        }
    }
}

#[cfg(not(target_os = "macos"))]
impl Sound for Player {
    fn position(&self) -> Duration {
        self.get_pos()
    }

    fn empty(&self) -> bool {
        Player::empty(self)
    }

    fn pause(&self) {
        Player::pause(self);
    }

    fn resume(&self) {
        Player::play(self);
    }
}

/// Opens the output device; replaced in tests.
#[cfg(not(target_os = "macos"))]
type OpenSink = fn() -> Result<MixerDeviceSink, DeviceSinkError>;

/// The `AudioFactory` of the app off macOS.
#[cfg(not(target_os = "macos"))]
pub fn output() -> Box<dyn AudioOutput> {
    Box::new(Device::new(DeviceSinkBuilder::open_default_sink))
}

/// The decoded file with the state of its playing.
#[cfg(not(target_os = "macos"))]
struct Track {
    pcm: Pcm,
    playback: Playback<Player>,
}

#[cfg(not(target_os = "macos"))]
struct Device {
    open_sink: OpenSink,
    /// Opened with the first file and kept: dropping it ends every sound and closes the stream.
    sink: Option<MixerDeviceSink>,
    track: Option<Track>,
}

#[cfg(not(target_os = "macos"))]
impl Device {
    fn new(open_sink: OpenSink) -> Device {
        Device {
            open_sink,
            sink: None,
            track: None,
        }
    }
}

/// Whole PCM as the `f32` the mixer takes.
#[cfg(not(target_os = "macos"))]
fn buffer(pcm: &Pcm) -> Result<SamplesBuffer, OpenError> {
    const RATE: SampleRate = SampleRate::new(crate::audio_pcm::RATE).unwrap();
    let channels = ChannelCount::new(pcm.channels()).ok_or(OpenError::Unsupported)?;
    Ok(SamplesBuffer::new(channels, RATE, floats(pcm.samples())))
}

#[cfg(not(target_os = "macos"))]
fn floats(samples: &[i16]) -> Vec<Sample> {
    samples
        .iter()
        .map(|s| Sample::from(*s) / 32_768.0)
        .collect()
}

#[cfg(not(target_os = "macos"))]
impl AudioOutput for Device {
    /// Decodes first, so a file that is not readable or not Opus is `Io` or `Unsupported` also
    /// where there is no sound device; then opens the default device once. A device that cannot
    /// be opened is `NoOutput` and the track stays as it was.
    fn open(&mut self, path: &Path) -> Result<Duration, OpenError> {
        let pcm = decode_file(path)?;
        if self.sink.is_none() {
            let mut sink = (self.open_sink)().map_err(|_| OpenError::NoOutput)?;
            sink.log_on_drop(false);
            self.sink = Some(sink);
        }
        let length = pcm.duration();
        self.track = Some(Track {
            pcm,
            playback: Playback::new(length),
        });
        Ok(length)
    }

    fn play(&mut self) -> Result<(), OpenError> {
        let (Some(track), Some(sink)) = (self.track.as_mut(), self.sink.as_ref()) else {
            return Err(OpenError::Unsupported);
        };
        let pcm = &track.pcm;
        track.playback.play(|| {
            let player = Player::connect_new(sink.mixer());
            player.append(buffer(pcm)?);
            Ok(player)
        })
    }

    fn pause(&mut self) {
        if let Some(track) = self.track.as_mut() {
            track.playback.pause();
        }
    }

    fn stop(&mut self) {
        if let Some(track) = self.track.as_mut() {
            track.playback.stop();
        }
    }

    fn position(&self) -> Duration {
        self.track
            .as_ref()
            .map_or(Duration::ZERO, |track| track.playback.position())
    }

    fn finished(&self) -> bool {
        self.track
            .as_ref()
            .is_some_and(|track| track.playback.finished())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const A: &[u8] = include_bytes!("../tests/fixtures/a_preskip312.opus");
    const B: &[u8] = include_bytes!("../tests/fixtures/b_short48.opus");
    const C: &[u8] = include_bytes!("../tests/fixtures/c_short4368.opus");
    const D: &[u8] = include_bytes!("../tests/fixtures/d_granule_unset.opus");
    const E: &[u8] = include_bytes!("../tests/fixtures/e_gain6db.opus");
    const F: &[u8] = include_bytes!("../tests/fixtures/f_stereo.opus");

    /// FNV-1a 64 over the samples' little-endian bytes: a change of the first frame, of the
    /// count or of the gain shows.
    fn checksum(pcm: &Pcm) -> u64 {
        pcm.samples()
            .iter()
            .flat_map(|s| s.to_le_bytes())
            .fold(0xcbf2_9ce4_8422_2325, |h, b| {
                (h ^ u64::from(b)).wrapping_mul(0x0000_0100_0000_01b3)
            })
    }

    // The fixtures are 26 packets of 20 ms (24 960 frames); the expected counts are the RFC rule
    // and agree with `opusinfo` (0.500, 0.519, 0.429 s) and `ffprobe` (granule 24 312).

    #[test]
    fn the_pre_skip_is_dropped_and_the_last_granule_ends_the_stream() {
        let pcm = decode(A).unwrap();
        assert_eq!((pcm.channels(), pcm.frames()), (1, 24_312 - 312));
        assert_eq!(pcm.duration(), Duration::from_millis(500));
        assert_eq!(checksum(&pcm), 17_939_034_267_030_010_465);
    }

    #[test]
    fn a_last_granule_48_frames_short_wins_over_the_decoded_count() {
        // Pre-skip 0; the packets hold 24 960 frames, the granule says 24 912 (research R5).
        assert_eq!(decode(B).unwrap().frames(), 24_912);
    }

    #[test]
    fn a_last_granule_4368_frames_short_wins_over_the_decoded_count() {
        assert_eq!(decode(C).unwrap().frames(), 20_592);
    }

    #[test]
    fn a_last_granule_of_minus_one_leaves_the_decoded_count_minus_the_pre_skip() {
        assert_eq!(decode(D).unwrap().frames(), 24_960 - 312);
    }

    #[test]
    fn the_output_gain_is_applied() {
        let plain = decode(A).unwrap();
        let loud = decode(E).unwrap();
        assert_eq!(loud.frames(), plain.frames());
        assert_ne!(checksum(&loud), checksum(&plain));
        assert_eq!(checksum(&loud), 1_350_837_221_486_292_560);
        let peak = |p: &Pcm| {
            p.samples()
                .iter()
                .map(|s| i32::from(*s).abs())
                .max()
                .unwrap()
        };
        // +6 dB is about twice the amplitude.
        assert!(peak(&loud) > peak(&plain) * 3 / 2);
    }

    #[test]
    fn stereo_keeps_both_channels() {
        let pcm = decode(F).unwrap();
        assert_eq!((pcm.channels(), pcm.frames()), (2, 24_000));
        assert_eq!(pcm.samples().len(), 48_000);
    }

    #[test]
    fn a_text_file_and_a_truncated_file_are_unsupported() {
        assert_eq!(
            decode(b"hello, this is not audio"),
            Err(OpenError::Unsupported)
        );
        assert_eq!(decode(b""), Err(OpenError::Unsupported));
        // Inside the first page, and inside the audio page.
        assert_eq!(decode(&A[..30]), Err(OpenError::Unsupported));
        assert_eq!(decode(&A[..A.len() - 100]), Err(OpenError::Unsupported));
    }

    #[test]
    fn a_chained_file_is_unsupported() {
        // Two streams with different serial numbers one after the other.
        let chained = [A, E].concat();
        assert_eq!(decode(&chained), Err(OpenError::Unsupported));
    }

    #[test]
    fn a_header_this_decoder_does_not_read_is_unsupported() {
        // The first page is the 27-byte header, one segment entry and the 19-byte `OpusHead`.
        let packet = 27 + usize::from(A[26]);
        assert_eq!(&A[packet..packet + 8], b"OpusHead");
        let page_len = packet + 19;
        // Each case changes one byte and rewrites the page checksum, so the reader accepts the
        // page and the header itself is what is refused.
        // Mapping family 1, three channels, no channels, major version 1.
        for (at, value) in [(18, 1), (9, 3), (9, 0), (8, 16)] {
            let mut bytes = A.to_vec();
            bytes[packet + at] = value;
            bytes[22..26].copy_from_slice(&[0; 4]);
            let crc = ogg_crc(&bytes[..page_len]);
            bytes[22..26].copy_from_slice(&crc.to_le_bytes());
            assert_eq!(
                decode(&bytes),
                Err(OpenError::Unsupported),
                "byte {at} = {value}"
            );
        }
        // The unchanged page is accepted by the same arithmetic: the checksum code is right.
        let mut same = A.to_vec();
        same[22..26].copy_from_slice(&[0; 4]);
        let crc = ogg_crc(&same[..page_len]);
        same[22..26].copy_from_slice(&crc.to_le_bytes());
        assert_eq!(same, A);
    }

    /// The Ogg page checksum (CRC-32, polynomial 0x04C11DB7, no reflection) of a whole page.
    fn ogg_crc(page: &[u8]) -> u32 {
        let mut crc = 0u32;
        for byte in page {
            crc ^= u32::from(*byte) << 24;
            for _ in 0..8 {
                crc = if crc & 0x8000_0000 != 0 {
                    (crc << 1) ^ 0x04C1_1DB7
                } else {
                    crc << 1
                };
            }
        }
        crc
    }

    #[test]
    fn a_missing_path_is_io() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(
            decode_file(&dir.path().join("missing.opus")),
            Err(OpenError::Io)
        );
    }

    #[test]
    fn a_file_on_disk_decodes_like_its_bytes() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a.opus");
        std::fs::write(&path, A).unwrap();
        assert_eq!(decode_file(&path), decode(A));
    }

    use std::cell::Cell;
    use std::rc::Rc;

    /// A `Sound` the test drives: where it is, whether it has run dry, whether it was paused.
    #[derive(Clone, Default)]
    struct Fake(Rc<State>);

    #[derive(Default)]
    struct State {
        position: Cell<Duration>,
        empty: Cell<bool>,
        paused: Cell<bool>,
    }

    impl Sound for Fake {
        fn position(&self) -> Duration {
            self.0.position.get()
        }
        fn empty(&self) -> bool {
            self.0.empty.get()
        }
        fn pause(&self) {
            self.0.paused.set(true);
        }
        fn resume(&self) {
            self.0.paused.set(false);
        }
    }

    const SECOND: Duration = Duration::from_secs(1);

    /// Plays a file of `length` on a fresh fake and returns both.
    fn playing(length: Duration) -> (Playback<Fake>, Fake) {
        let fake = Fake::default();
        let mut playback = Playback::new(length);
        playback.play(|| Ok(fake.clone())).unwrap();
        (playback, fake)
    }

    #[test]
    fn nothing_is_finished_or_moving_before_play() {
        let playback = Playback::<Fake>::new(2 * SECOND);
        assert!(!playback.finished());
        assert_eq!(playback.position(), Duration::ZERO);
    }

    #[test]
    fn the_position_is_the_sounds_not_a_clock() {
        let (playback, fake) = playing(10 * SECOND);
        assert_eq!(playback.position(), Duration::ZERO);
        fake.0.position.set(3 * SECOND);
        assert_eq!(playback.position(), 3 * SECOND);
        // A sound that counts past the length is shown at the length.
        fake.0.position.set(11 * SECOND);
        assert_eq!(playback.position(), 10 * SECOND);
    }

    #[test]
    fn finished_only_when_the_sound_is_empty() {
        let (playback, fake) = playing(2 * SECOND);
        // The position has reached the length and the player still holds the tail: not finished.
        fake.0.position.set(2 * SECOND);
        assert!(!playback.finished());
        fake.0.empty.set(true);
        assert!(playback.finished());
        assert_eq!(playback.position(), 2 * SECOND);
    }

    #[test]
    fn a_pause_keeps_the_position_and_a_resume_continues_from_it() {
        let (mut playback, fake) = playing(10 * SECOND);
        fake.0.position.set(2 * SECOND);
        playback.pause();
        assert!(fake.0.paused.get());
        assert_eq!(playback.position(), 2 * SECOND);
        assert!(!playback.finished());
        let mut starts = 0;
        playback
            .play(|| {
                starts += 1;
                Ok(Fake::default())
            })
            .unwrap();
        assert_eq!(
            (starts, fake.0.paused.get()),
            (0, false),
            "resumed, not restarted"
        );
        fake.0.position.set(3 * SECOND);
        assert_eq!(playback.position(), 3 * SECOND);
        // Playing already: nothing starts either.
        playback.play(|| panic!("started while playing")).unwrap();
    }

    #[test]
    fn after_the_end_play_starts_again_from_the_beginning_with_a_new_sound() {
        let (mut playback, first) = playing(2 * SECOND);
        first.0.position.set(2 * SECOND);
        first.0.empty.set(true);
        assert!(playback.finished());
        let second = Fake::default();
        playback.play(|| Ok(second.clone())).unwrap();
        assert!(!playback.finished());
        assert_eq!(playback.position(), Duration::ZERO);
        // The first sound is no longer held by the playback (only by the test's handle).
        assert_eq!(Rc::strong_count(&first.0), 1);
    }

    #[test]
    fn a_start_that_fails_leaves_the_state() {
        let mut playback = Playback::<Fake>::new(SECOND);
        assert_eq!(
            playback.play(|| Err(OpenError::NoOutput)),
            Err(OpenError::NoOutput)
        );
        assert!(!playback.finished());
        assert_eq!(playback.position(), Duration::ZERO);
        // And it can still start.
        playback.play(|| Ok(Fake::default())).unwrap();
    }

    #[test]
    fn stop_drops_the_sound_and_clears_the_end() {
        let (mut playback, fake) = playing(2 * SECOND);
        fake.0.position.set(SECOND);
        playback.stop();
        assert_eq!(playback.position(), Duration::ZERO);
        assert!(!playback.finished());
        assert_eq!(Rc::strong_count(&fake.0), 1);
        // A file that had ended is not finished after a stop either.
        let (mut ended, sound) = playing(SECOND);
        sound.0.empty.set(true);
        assert!(ended.finished());
        ended.stop();
        assert!(!ended.finished());
    }

    #[test]
    fn a_pause_at_the_end_is_the_end() {
        let (mut playback, fake) = playing(SECOND);
        fake.0.empty.set(true);
        playback.pause();
        assert!(playback.finished());
        assert!(!fake.0.paused.get(), "an ended sound is not paused");
        assert_eq!(playback.position(), SECOND);
    }

    #[test]
    fn a_sound_that_drains_as_it_is_paused_is_finished_and_play_restarts_it() {
        let (mut playback, first) = playing(SECOND);
        playback.pause();
        assert!(first.0.paused.get());
        assert!(!playback.finished());
        // `pause` is a flag: the queue ran dry before it took effect.
        first.0.empty.set(true);
        assert!(playback.finished());
        assert_eq!(playback.position(), SECOND);
        let second = Fake::default();
        playback.play(|| Ok(second.clone())).unwrap();
        assert!(!playback.finished());
        assert_eq!(playback.position(), Duration::ZERO);
        assert_eq!(Rc::strong_count(&first.0), 1, "restarted, not resumed");
        assert!(!second.0.paused.get());
    }
}

/// The part of the output that can run without a sound device. What it plays is heard in 8.3.
#[cfg(all(test, not(target_os = "macos")))]
mod device_tests {
    use super::*;

    const A: &[u8] = include_bytes!("../tests/fixtures/a_preskip312.opus");

    #[test]
    fn samples_become_floats_in_minus_one_to_one() {
        assert_eq!(
            floats(&[0, 16_384, -32_768, 32_767]),
            [0.0, 0.5, -1.0, 32_767.0 / 32_768.0]
        );
    }

    #[test]
    fn the_buffer_is_the_decoded_file_at_48_khz() {
        use rodio::Source;
        let pcm = decode(A).unwrap();
        let buffer = buffer(&pcm).unwrap();
        assert_eq!(buffer.channels().get(), 1);
        assert_eq!(buffer.sample_rate().get(), 48_000);
        assert_eq!(buffer.total_duration(), Some(pcm.duration()));
    }

    /// A device opener that must not be called.
    fn never() -> Result<MixerDeviceSink, DeviceSinkError> {
        panic!("the device was asked for")
    }

    fn no_device() -> Result<MixerDeviceSink, DeviceSinkError> {
        Err(DeviceSinkError::NoDevice)
    }

    fn write(dir: &tempfile::TempDir, bytes: &[u8]) -> std::path::PathBuf {
        let path = dir.path().join("a.opus");
        std::fs::write(&path, bytes).unwrap();
        path
    }

    #[test]
    fn a_file_that_is_not_readable_or_not_opus_fails_before_any_device_is_asked() {
        let dir = tempfile::tempdir().unwrap();
        let mut device = Device::new(never);
        assert_eq!(
            device.open(&dir.path().join("missing.opus")),
            Err(OpenError::Io)
        );
        assert_eq!(
            device.open(&write(&dir, b"not audio")),
            Err(OpenError::Unsupported)
        );
    }

    #[test]
    fn a_device_that_cannot_be_opened_is_no_output_and_nothing_can_play() {
        let dir = tempfile::tempdir().unwrap();
        let mut device = Device::new(no_device);
        assert_eq!(device.open(&write(&dir, A)), Err(OpenError::NoOutput));
        assert_eq!(device.play(), Err(OpenError::Unsupported));
        assert_eq!(device.position(), Duration::ZERO);
        assert!(!device.finished());
    }

    #[test]
    fn the_real_device_opens_the_file_or_says_there_is_no_output() {
        let dir = tempfile::tempdir().unwrap();
        // A machine with a sound device opens it, one without (the VM) says so; nothing else.
        match output().open(&write(&dir, A)) {
            Ok(length) => assert_eq!(length, Duration::from_millis(500)),
            Err(error) => assert_eq!(error, OpenError::NoOutput),
        }
    }

    #[test]
    fn play_before_open_is_unsupported_and_the_rest_do_nothing() {
        let mut device = Device::new(never);
        assert_eq!(device.play(), Err(OpenError::Unsupported));
        device.pause();
        device.stop();
        assert_eq!(device.position(), Duration::ZERO);
        assert!(!device.finished());
    }
}
