//! Plays queued speech on the default output.
use super::kokoro::RATE;
use std::collections::VecDeque;
use windows::Win32::Media::Audio::{
    CALLBACK_NULL, HWAVEOUT, WAVE_FORMAT_PCM, WAVE_MAPPER, WAVEFORMATEX, WAVEHDR, WHDR_DONE,
    waveOutClose, waveOutOpen, waveOutPrepareHeader, waveOutReset, waveOutUnprepareHeader,
    waveOutWrite,
};
use windows::core::PSTR;

const HEADER: u32 = size_of::<WAVEHDR>() as u32;

/// Dropping this stops at once.
pub struct Player {
    out: HWAVEOUT,
    /// Windows reads both until the header is marked done.
    queue: VecDeque<(Box<WAVEHDR>, Vec<i16>)>,
}

impl Player {
    pub fn open() -> Option<Self> {
        let format = WAVEFORMATEX {
            wFormatTag: WAVE_FORMAT_PCM as u16,
            nChannels: 1,
            nSamplesPerSec: RATE,
            nAvgBytesPerSec: RATE * 2,
            nBlockAlign: 2,
            wBitsPerSample: 16,
            cbSize: 0,
        };
        let mut out = HWAVEOUT::default();
        // SAFETY: both pointers are to locals that outlive the call.
        let failed = unsafe {
            waveOutOpen(
                Some(&mut out),
                WAVE_MAPPER,
                &format,
                None,
                None,
                CALLBACK_NULL,
            )
        };
        (failed == 0).then(|| Self {
            out,
            queue: VecDeque::new(),
        })
    }
    pub fn play(&mut self, mut samples: Vec<i16>) {
        self.release();
        let mut header = Box::new(WAVEHDR {
            lpData: PSTR(samples.as_mut_ptr().cast()),
            dwBufferLength: (samples.len() * 2) as u32,
            ..Default::default()
        });
        // SAFETY: the boxed header and its samples keep their addresses in the
        // queue until Windows is done with them.
        unsafe {
            if waveOutPrepareHeader(self.out, &mut *header, HEADER) != 0 {
                return;
            }
            if waveOutWrite(self.out, &mut *header, HEADER) != 0 {
                waveOutUnprepareHeader(self.out, &mut *header, HEADER);
                return;
            }
        }
        self.queue.push_back((header, samples))
    }
    fn is_done(header: &WAVEHDR) -> bool {
        // SAFETY: a live header. Windows packs it, so the field may be unaligned.
        let flags = unsafe { (&raw const header.dwFlags).read_unaligned() };
        flags & WHDR_DONE != 0
    }
    pub fn finished(&self) -> bool {
        self.queue.iter().all(|(header, _)| Self::is_done(header))
    }
    fn release(&mut self) {
        while self.queue.front().is_some_and(|(h, _)| Self::is_done(h)) {
            if let Some((mut header, _samples)) = self.queue.pop_front() {
                // SAFETY: the header was prepared on this output and is done.
                unsafe { waveOutUnprepareHeader(self.out, &mut *header, HEADER) };
            }
        }
    }
}

impl Drop for Player {
    fn drop(&mut self) {
        // SAFETY: resetting marks every header done before its memory goes.
        unsafe { waveOutReset(self.out) };
        self.release();
        unsafe { waveOutClose(self.out) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};

    #[test]
    #[ignore = "plays a moment of silence on the default output"]
    fn speech_ends_or_stops_at_once() {
        let quiet = |seconds: f32| vec![0i16; (RATE as f32 * seconds) as usize];
        let mut player = Player::open().unwrap();
        player.play(quiet(0.2));
        player.play(quiet(0.2));
        assert!(!player.finished());
        let start = Instant::now();
        while !player.finished() {
            assert!(start.elapsed() < Duration::from_secs(4));
            std::thread::sleep(Duration::from_millis(20));
        }
        player.play(quiet(30.));
        assert_eq!(player.queue.len(), 1, "Finished audio is let go");
        let start = Instant::now();
        drop(player);
        assert!(start.elapsed() < Duration::from_secs(2));
    }
}
