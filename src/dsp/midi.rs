//! Allocation-free polyphonic MIDI state passed from the audio loop to modular FX cards.

pub const MAX_MIDI_VOICES: usize = 8;

#[derive(Clone, Copy, Default, Debug)]
pub struct MidiVoice {
    pub active: bool,
    pub note: u8,
    pub velocity: f32,
    pub freq_hz: f32,
    pub age: u64,
}

#[derive(Clone, Debug)]
pub struct MidiState {
    pub voices: [MidiVoice; MAX_MIDI_VOICES],
    pub pitch_bend_semi: f32,
    pub last_note_hz: f32,
    pub any_active: bool,
    pub counter: u64,
}

impl Default for MidiState {
    fn default() -> Self {
        Self {
            voices: [MidiVoice::default(); MAX_MIDI_VOICES],
            pitch_bend_semi: 0.0,
            last_note_hz: 130.81278, // C3
            any_active: false,
            counter: 0,
        }
    }
}

#[inline]
pub fn midi_note_to_hz(note: f32) -> f32 {
    440.0 * 2.0_f32.powf((note - 69.0) * (1.0 / 12.0))
}

impl MidiState {
    pub fn reset(&mut self) {
        self.voices = [MidiVoice::default(); MAX_MIDI_VOICES];
        self.pitch_bend_semi = 0.0;
        self.any_active = false;
        self.counter = 0;
    }

    #[inline]
    pub fn note_on(&mut self, note: u8, velocity: f32) {
        if velocity <= 0.0 {
            self.note_off(note);
            return;
        }
        self.counter = self.counter.wrapping_add(1);
        let freq_hz = midi_note_to_hz(note as f32);
        self.last_note_hz = freq_hz;

        let target_idx = if let Some(i) = self.voices.iter().position(|v| v.active && v.note == note) {
            i
        } else if let Some(i) = self.voices.iter().position(|v| !v.active) {
            i
        } else {
            self.voices
                .iter()
                .enumerate()
                .min_by_key(|(_, v)| v.age)
                .map(|(i, _)| i)
                .unwrap_or(0)
        };

        self.voices[target_idx] = MidiVoice {
            active: true,
            note,
            velocity: velocity.clamp(0.0, 1.0),
            freq_hz,
            age: self.counter,
        };
        self.any_active = true;
    }

    #[inline]
    pub fn note_off(&mut self, note: u8) {
        let mut active = false;
        for v in &mut self.voices {
            if v.active && v.note == note {
                v.active = false;
            }
            if v.active {
                active = true;
            }
        }
        self.any_active = active;
    }

    #[inline]
    pub fn set_pitch_bend(&mut self, norm_0_1: f32) {
        self.pitch_bend_semi = (norm_0_1.clamp(0.0, 1.0) - 0.5) * 4.0;
    }

    #[inline]
    pub fn active_count(&self) -> usize {
        self.voices.iter().filter(|v| v.active).count()
    }

    #[inline]
    pub fn bend_ratio(&self) -> f32 {
        2.0_f32.powf(self.pitch_bend_semi * (1.0 / 12.0))
    }

    #[inline]
    pub fn highest_active_hz(&self) -> Option<f32> {
        let mut best: Option<f32> = None;
        for v in &self.voices {
            if v.active {
                best = Some(match best {
                    Some(prev) => prev.max(v.freq_hz),
                    None => v.freq_hz,
                });
            }
        }
        best.map(|f| f * self.bend_ratio())
    }
}
