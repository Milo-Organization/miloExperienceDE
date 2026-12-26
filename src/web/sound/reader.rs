//! Reads the samples of a file from any moment on.

use super::Sample;
use super::bytes::Bytes;
use super::guide::{Frames, Guide};
use super::movie;
use super::mp3::Decoder;
use super::mp3::header::MOST;
use alloc::vec;
use alloc::vec::Vec;

/// How many frames before the first one a decoder has to see, so that it knows all that
/// the first one needs.
const BEFORE: usize = 10;
/// How many samples to read at once from files that have them as they are.
pub const COUNT: usize = 1024;

/// What came out of reading.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Step {
    Some,
    /// The rest is not there yet.
    Later,
    End,
}

#[derive(Default)]
pub struct Reader {
    /// The sample that comes next.
    pub now: u64,
    /// Where the decoder is, if it has started.
    frame: Option<Frame>,
    decoder: Option<Decoder>,
    movie: movie::Reader,
}

struct Frame {
    place: usize,
    /// How many samples to forget before the next one counts.
    skip: usize,
}

impl Reader {
    /// Goes to another sample.
    pub fn go_to(&mut self, sample: u64) {
        (self.now, self.frame) = (sample, None);
        self.movie.forget();
    }

    /// Adds the next samples. `length` is how many the file has, and `is_whole` says
    /// whether all of it is there.
    pub fn read(
        &mut self,
        bytes: &Bytes,
        guide: &Guide,
        length: Option<u64>,
        is_whole: bool,
        samples: &mut Vec<Sample>,
    ) -> Step {
        let at_end = if is_whole { Step::End } else { Step::Later };
        // Only a guess says when a file ends that is not all there, but films know it.
        let is_sure = is_whole || matches!(guide, Guide::Movie(movie) if movie.knows_time());
        if is_sure && length.is_none_or(|length| self.now >= length) {
            return Step::End;
        }
        let first = samples.len();
        let is_there = match guide {
            Guide::Wav(format) => {
                let step = format.step();
                let place = format.start + self.now as usize * step;
                let end = format.size.map_or(usize::MAX, |size| format.start + size);
                let mut data = vec![0; (COUNT * step).min(end.saturating_sub(place))];
                let count = bytes.read(place, &mut data);
                let moments = data[..count].chunks_exact(step);
                samples.extend(moments.map(|bytes| format.sample(bytes)));
                samples.len() > first
            }
            Guide::Mp3(frames) => self.read_frame(bytes, frames, samples).is_some(),
            Guide::Movie(movie) => {
                let rate = guide.rate(bytes).unwrap_or(super::pace::RATE);
                let reader = &mut self.movie;
                reader.read(bytes, movie, rate, self.now, samples).is_some()
            }
            Guide::Unknown | Guide::Later(_) => false,
            Guide::Nothing => return Step::End,
        };
        let is_stream = matches!(guide, Guide::Movie(movie) if movie.is_stream());
        if !is_there && is_stream {
            // Scripts can still bring what is missing, even if they brought the end.
            return Step::Later;
        }
        if !is_there {
            return at_end;
        }
        if let Some(length) = length.filter(|_| is_sure) {
            let left = length.saturating_sub(self.now) as usize;
            samples.truncate(first.saturating_add(left));
        }
        self.now += (samples.len() - first) as u64;
        Step::Some
    }

    fn read_frame(
        &mut self,
        bytes: &Bytes,
        frames: &Frames,
        samples: &mut Vec<Sample>,
    ) -> Option<()> {
        let decoder = self.decoder.get_or_insert_with(Decoder::new);
        let frame = match &mut self.frame {
            Some(frame) => frame,
            None => {
                let wanted = self.now as usize + frames.quiet.0;
                let size = frames.first.samples();
                // The frame that has it must be there, or this would start too early.
                frames.place_of(bytes, wanted / size)?;
                let number = (wanted / size).saturating_sub(BEFORE);
                decoder.forget();
                self.frame.insert(Frame {
                    place: frames.place_of(bytes, number)?,
                    skip: wanted - number * size,
                })
            }
        };
        loop {
            let (place, header) = frames.frame_from(bytes, frame.place)?;
            let mut data = [0; MOST];
            let data = &mut data[..header.size.min(MOST)];
            if bytes.read(place, data) < data.len() {
                return None;
            }
            frame.place = place + header.size;
            let first = samples.len();
            decoder.read(&header, data, samples);
            let skip = frame.skip.min(samples.len() - first);
            samples.drain(first..first + skip);
            frame.skip -= skip;
            if samples.len() > first {
                return Some(());
            }
        }
    }
}
