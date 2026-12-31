//! What places sound like: leaves, insects, waves, caves, glass forests, ice, embers, old stones,
//! the life of the station. Each loop has silences of its own in it, and lasts another time than
//! the others: what is heard together is not twice the same. Over them, calls heard once, far or
//! near, that each world pitches its own way.

use super::*;

/// From 0 to 1, by draws.
fn unit(noise: &mut Noise) -> f32 {
    (noise.next() + 1.0) * 0.5
}

/// Dies away before its end, whatever it is.
fn shut(t: f32, seconds: f32) -> f32 {
    ((seconds - t) * 20.0).clamp(0.0, 1.0)
}

/// A breath of air in the open: it comes, it goes, and there is nothing for a while.
pub fn breeze() -> Clip {
    let long = 19.0;
    let mut tape = Tape::looped(long);
    let breath = |t: f32| {
        let one = swell((t - 1.0).clamp(0.0, 7.0), 7.0).powi(2);
        let two = swell((t - 11.0).clamp(0.0, 5.0), 5.0).powi(2);
        one + 0.6 * two
    };
    tape.noise(201, 1.1, false, |t| {
        (420.0 + 380.0 * breath(t), 0.04 + breath(t))
    });
    tape.done(0.35)
}

/// Leaves by the thousand, brushing each other.
pub fn leaves() -> Clip {
    let long = 17.0;
    let mut tape = Tape::looped(long);
    let stir = |t: f32| {
        0.25 + 0.75 * swell((t - 2.0).clamp(0.0, 6.0), 6.0)
            + 0.5 * swell((t - 10.5).clamp(0.0, 4.0), 4.0)
    };
    tape.noise(203, 0.9, true, |t| (2_900.0, 0.25 * stir(t)));
    // Each of the nearest is heard apart.
    let mut draws = Noise(0x1EAF);
    for k in 0..260 {
        let at = unit(&mut draws) * long;
        let (pan, dull) = (draws.next() * 0.9, 40.0 + 50.0 * unit(&mut draws));
        let loud = stir(at) * (0.08 + 0.14 * unit(&mut draws));
        let mut own = Noise(7_001 + k * 97);
        let mut filter = Filter::default();
        let hertz = 1_700.0 + 1_600.0 * unit(&mut draws);
        tape.add(at, 0.16, pan, |t| {
            filter.run(own.next(), hertz, 0.7);
            filter.band * struck(t, 0.012, dull) * loud * shut(t, 0.16)
        });
    }
    tape.done(0.4)
}

/// Insects that answer each other, by bursts: each at its pitch, in its place.
pub fn insects() -> Clip {
    let long = 23.0;
    let mut tape = Tape::looped(long);
    let mut draws = Noise(0xC21C);
    for (hertz, beat, pan) in [
        (3_150.0, 0.052, -0.75),
        (2_740.0, 0.071, 0.6),
        (3_020.0, 0.044, 0.1),
        (2_330.0, 0.11, -0.3),
    ] {
        let mut at = unit(&mut draws) * 3.0;
        while at < long - 2.5 {
            // A song of some chirps of three or four beats.
            let chirps = 2 + (unit(&mut draws) * 5.0) as i32;
            for _ in 0..chirps {
                let beats = 3 + (unit(&mut draws) * 2.0) as i32;
                for b in 0..beats {
                    let from = at + b as f32 * beat * 0.5;
                    let far = 0.3 + 0.2 * b as f32;
                    tape.add(from, beat * 0.45, pan, |t| {
                        sine(hertz, t) * swell(t, beat * 0.45) * far * 0.3
                    });
                }
                at += beat * 0.5 * beats as f32 + 0.22 + 0.2 * unit(&mut draws);
            }
            at += 1.0 + 4.5 * unit(&mut draws);
        }
    }
    tape.echo(0.11, 0.2);
    tape.done(0.3)
}

/// Waves on a shore, one after the other, none like the last.
pub fn surf() -> Clip {
    let long = 26.0;
    let mut tape = Tape::looped(long);
    let waves = [
        (0.5, 6.5, 1.0),
        (7.5, 5.5, 0.7),
        (13.5, 7.0, 0.95),
        (20.0, 5.5, 0.6),
    ];
    let wave = |t: f32| -> (f32, f32) {
        // It gathers, breaks, then draws back over the sand.
        waves.iter().fold((0.0, 0.0), |(up, back), (at, w, loud)| {
            let s = ((t - at) / w).clamp(0.0, 1.0);
            let rise = (s / 0.35).min(1.0).powi(2) * (1.0 - ((s - 0.35) / 0.35).clamp(0.0, 1.0));
            (up + rise * loud, back + swell(s - 0.42, 0.58) * loud)
        })
    };
    tape.noise(211, 0.9, false, |t| {
        (260.0 + 800.0 * wave(t).0, 0.12 + wave(t).0)
    });
    tape.noise(212, 0.8, true, |t| {
        (3_100.0 - 900.0 * wave(t).0, 0.32 * wave(t).1)
    });
    tape.done(0.5)
}

/// Water falling drop by drop in a cave, and the cave that answers.
pub fn drips() -> Clip {
    let long = 31.0;
    let mut tape = Tape::looped(long);
    let mut draws = Noise(0xD21F);
    let mut at = 0.6;
    while at < long - 1.0 {
        let hertz = 620.0 + 900.0 * unit(&mut draws);
        let (pan, loud) = (draws.next() * 0.8, 0.25 + 0.75 * unit(&mut draws).powi(2));
        let mut phase = 0.0;
        tape.add(at, 0.3, pan, |t| {
            // A bubble closes: its note goes up.
            phase += TAU * hertz * (1.0 + 2.2 * t) * DT;
            phase.sin() * struck(t, 0.003, 24.0) * loud * shut(t, 0.3)
        });
        at += if unit(&mut draws) > 0.6 {
            0.28
        } else {
            0.9 + 2.6 * unit(&mut draws)
        };
    }
    tape.echo(0.34, 0.48);
    tape.done(0.4)
}

/// The breath of a cave, very low.
pub fn hollow() -> Clip {
    let long = 21.0;
    let mut tape = Tape::looped(long);
    tape.noise(221, 0.32, true, |t| {
        (
            112.0 + 30.0 * sine(1.0 / long, t),
            0.4 + 0.35 * sine(2.0 / long, t),
        )
    });
    tape.noise(222, 0.25, true, |t| {
        (
            238.0 + 22.0 * sine(3.0 / long, t),
            0.13 + 0.12 * sine(1.0 / long, t + 4.0),
        )
    });
    tape.done(0.4)
}

/// A wood of glass in the least air: high notes far apart, that stay.
pub fn glass() -> Clip {
    let long = 37.0;
    let mut tape = Tape::looped(long);
    let mut draws = Noise(0x61A5);
    let scale = [81.0, 84.0, 86.0, 89.0, 91.0, 93.0, 98.0];
    let mut at = 0.8;
    while at < long - 1.0 {
        let hertz = note(scale[(unit(&mut draws) * 6.99) as usize]);
        let (pan, loud) = (draws.next() * 0.9, 0.2 + 0.8 * unit(&mut draws).powi(2));
        tape.add(at, 3.6, pan, |t| {
            (sine(hertz, t) + 0.4 * sine(hertz * 2.76, t) * (-6.0 * t).exp())
                * struck(t, 0.02, 1.5)
                * loud
                * shut(t, 3.6)
        });
        at += if unit(&mut draws) > 0.55 {
            0.13
        } else {
            1.0 + 4.0 * unit(&mut draws)
        };
    }
    tape.echo(0.43, 0.4);
    tape.done(0.32)
}

/// Among the mushrooms: something bubbles, something swells and lets its air go.
pub fn spores() -> Clip {
    let long = 27.0;
    let mut tape = Tape::looped(long);
    let mut draws = Noise(0x5B02);
    for _ in 0..34 {
        let at = unit(&mut draws) * long;
        let hertz = 150.0 + 260.0 * unit(&mut draws);
        let (pan, loud) = (draws.next() * 0.8, 0.2 + 0.5 * unit(&mut draws));
        let mut phase = 0.0;
        tape.add(at, 0.24, pan, |t| {
            phase += TAU * hertz * (1.0 + 4.0 * t) * DT;
            phase.sin() * struck(t, 0.012, 20.0) * loud * shut(t, 0.24)
        });
    }
    tape.noise(231, 0.6, true, |t| {
        let puff: f32 = [3.0, 10.5, 16.0, 23.0]
            .into_iter()
            .map(|at| {
                if t < at {
                    0.0
                } else {
                    struck(t - at, 0.25, 1.7)
                }
            })
            .sum();
        // (Closed again before the loop goes round.)
        (780.0, puff * 0.3 * ((long - t) * 1.2).min(1.0))
    });
    tape.echo(0.21, 0.3);
    tape.done(0.36)
}

/// Ice that works: creaks, long and low, and grains that glitter.
pub fn ice() -> Clip {
    let long = 29.0;
    let mut tape = Tape::looped(long);
    let mut draws = Noise(0x1CE1);
    for at in [2.2, 7.9, 9.0, 15.4, 21.7, 26.0] {
        let hertz = 90.0 + 140.0 * unit(&mut draws);
        let (pan, bend) = (draws.next() * 0.8, draws.next() * 0.5);
        let mut phase = 0.0;
        tape.add(at, 1.1, pan, |t| {
            // It sticks and slips, faster and faster.
            phase += TAU * (18.0 + 46.0 * t) * DT;
            let slips = (phase.sin() * 0.5 + 0.5).powi(8);
            sine(hertz * (1.0 + bend * t), t) * slips * swell(t, 1.1) * 0.9
        });
    }
    for _ in 0..70 {
        let at = unit(&mut draws) * long;
        let hertz = 2_600.0 + 2_400.0 * unit(&mut draws);
        let (pan, loud) = (draws.next(), 0.05 + 0.13 * unit(&mut draws));
        tape.add(at, 0.2, pan, |t| {
            sine(hertz, t) * struck(t, 0.002, 26.0) * loud * shut(t, 0.2)
        });
    }
    tape.echo(0.29, 0.4);
    tape.done(0.4)
}

/// Embers under the crust: crackles over a low fire.
pub fn embers() -> Clip {
    let long = 13.0;
    let mut tape = Tape::looped(long);
    tape.noise(241, 0.9, false, |t| {
        (
            150.0 + 30.0 * sine(2.0 / long, t),
            0.75 + 0.25 * sine(5.0 / long, t),
        )
    });
    let mut draws = Noise(0xE4BE);
    for k in 0..150 {
        let at = unit(&mut draws) * long;
        let hertz = 900.0 + 2_300.0 * unit(&mut draws);
        let (pan, loud) = (draws.next() * 0.9, 0.2 + 1.3 * unit(&mut draws).powi(4));
        let mut own = Noise(9_001 + k * 131);
        let mut filter = Filter::default();
        tape.add(at, 0.06, pan, |t| {
            filter.run(own.next(), hertz, 0.5);
            filter.band * struck(t, 0.001, 90.0) * loud * shut(t, 0.06)
        });
    }
    tape.done(0.42)
}

/// Near the old stones: a chord that beats slowly, and never quite settles.
pub fn stones() -> Clip {
    let long = 32.0;
    let mut tape = Tape::looped(long);
    for (k, n) in [38.0, 45.0, 45.1, 57.0, 63.9, 64.0].into_iter().enumerate() {
        let hertz = whole(note(n), long);
        let turn = (k + 1) as f32 / long;
        tape.add(0.0, long, k as f32 * 0.32 - 0.8, |t| {
            sine(hertz, t) * (0.5 + 0.5 * sine(turn, t)) / (1.0 + k as f32 * 0.45)
        });
    }
    tape.noise(251, 0.2, true, |t| {
        (520.0 + 60.0 * sine(2.0 / long, t), 0.05)
    });
    tape.done(0.4)
}

/// People in the halls of the station, far off: a murmur, a lift, a notice of two notes.
pub fn halls() -> Clip {
    let long = 41.0;
    let mut tape = Tape::looped(long);
    // Voices, but no words: the mouth shapes a hum.
    let mut draws = Noise(0x4A11);
    let mut at = 0.4;
    while at < long - 2.0 {
        let hertz = 105.0 + 110.0 * unit(&mut draws);
        let (pan, loud) = (draws.next() * 0.9, 0.15 + 0.35 * unit(&mut draws));
        let says = 0.12 + 0.16 * unit(&mut draws);
        let vowel = 2.0 + 4.0 * unit(&mut draws);
        let words = 3 + (unit(&mut draws) * 6.0) as i32;
        for k in 0..words {
            let lilt = 1.0 + 0.09 * draws.next();
            tape.add(at + k as f32 * says * 1.15, says, pan, |t| {
                let h = hertz * lilt;
                (sine(h, t) + 0.6 * sine(h * vowel.round(), t) + 0.3 * sine(h * 3.0, t))
                    * swell(t, says)
                    * loud
            });
        }
        at += 0.5 + 1.9 * unit(&mut draws);
    }
    for (at, n) in [(6.0, 76.0), (6.45, 72.0), (28.0, 69.0), (28.45, 76.0)] {
        tape.add(at, 1.4, 0.3, |t| {
            bell(note(n), t) * struck(t, 0.01, 3.4) * 0.5 * shut(t, 1.4)
        });
    }
    tape.noise(261, 0.5, true, |t| {
        // A lift goes by.
        let s = swell((t - 17.0).clamp(0.0, 4.0), 4.0);
        (260.0 + 260.0 * s, 0.5 * s * s)
    });
    tape.echo(0.17, 0.42);
    tape.done(0.32)
}

/// One's own breath in the suit, where there is no air to carry anything else.
pub fn breath() -> Clip {
    let long = 14.4;
    let mut tape = Tape::looped(long);
    let each = 3.6;
    tape.noise(271, 0.6, true, |t| {
        let s = t % each;
        let takes = swell(s.min(1.2), 1.2).powi(2);
        let gives = swell((s - 1.5).clamp(0.0, 1.7), 1.7).powi(2);
        (
            900.0 * takes + 480.0 * gives + 200.0,
            0.55 * takes + 0.9 * gives,
        )
    });
    tape.done(0.3)
}

/// How many calls there are.
pub const CALLS: u8 = 10;

/// Something calls: a different throat for each number.
pub fn call(which: u8) -> Clip {
    let mut tape = Tape::new(3.2);
    let pan = [-0.7, 0.6, -0.2, 0.8, -0.5, 0.3, -0.8, 0.1, 0.7, -0.4][which as usize % 10];
    // A voice whose pitch goes as asked, with some of its octaves.
    let mut sing = |at: f32, long: f32, loud: f32, rough: f32, pitch: &dyn Fn(f32) -> f32| {
        let mut phase = 0.0f32;
        tape.add(at, long, pan, |t| {
            phase += TAU * pitch(t / long) * DT;
            let throat = 1.0 + rough * sine(31.0, t);
            (phase.sin() + 0.3 * (2.0 * phase).sin() + 0.12 * (3.0 * phase).sin())
                * swell(t, long).powf(0.7)
                * throat
                * loud
        });
    };
    match which % CALLS {
        // Three quick drops of voice.
        0 => {
            for k in 0..3 {
                sing(k as f32 * 0.19, 0.12, 0.8, 0.0, &|s| 2_600.0 - 900.0 * s);
            }
        }
        // A trill that goes up.
        1 => {
            for k in 0..9 {
                let base = 1_500.0 + 70.0 * k as f32;
                sing(k as f32 * 0.075, 0.06, 0.4 + 0.06 * k as f32, 0.0, &|s| {
                    base + 240.0 * s
                });
            }
        }
        // Two hoots.
        2 => {
            sing(0.0, 0.42, 0.8, 0.0, &|s| 330.0 + 30.0 * (s * 3.1).sin());
            sing(0.62, 0.8, 1.0, 0.0, &|s| 318.0 - 40.0 * s);
        }
        // A croak.
        3 => {
            for k in 0..2 {
                sing(k as f32 * 0.55, 0.36, 1.0, 0.9, &|s| 145.0 + 35.0 * s);
            }
        }
        // A long whoop.
        4 => sing(0.0, 1.0, 1.0, 0.0, &|s| 260.0 + 620.0 * s * s),
        // Something knocks on hollow wood.
        5 => {
            for k in 0..7 {
                tape.add(k as f32 * 0.1, 0.09, pan, |t| {
                    sine(690.0 - 12.0 * k as f32, t) * struck(t, 0.001, 60.0)
                });
            }
        }
        // Something very large, very far.
        6 => {
            sing(0.0, 2.1, 1.0, 0.25, &|s| 92.0 + 46.0 * (s * 3.1).sin());
            sing(1.5, 1.4, 0.6, 0.25, &|s| 118.0 - 40.0 * s);
        }
        // A whistle that hesitates.
        7 => {
            sing(0.0, 0.3, 0.6, 0.0, &|_| 1_180.0);
            sing(0.42, 0.9, 0.9, 0.0, &|s| {
                1_480.0 - 420.0 * s + 40.0 * (s * 44.0).sin()
            });
        }
        // Two that answer each other.
        8 => {
            sing(0.0, 0.2, 0.9, 0.0, &|s| 880.0 + 300.0 * s);
            sing(0.34, 0.2, 0.5, 0.0, &|s| 1_170.0 - 260.0 * s);
            sing(0.9, 0.2, 0.9, 0.0, &|s| 880.0 + 300.0 * s);
        }
        // A purr that rises.
        _ => sing(0.0, 1.3, 0.9, 0.95, &|s| 210.0 + 130.0 * s),
    }
    tape.echo(0.23, 0.34);
    tape.done(0.45)
}

/// A storm beyond the horizon, or the ground settling.
pub fn rumble() -> Clip {
    let mut tape = Tape::new(4.6);
    tape.noise(281, 0.6, false, |t| {
        let rolls = struck(t, 0.4, 1.0) + 0.6 * struck((t - 1.1).max(0.0), 0.3, 1.3);
        (95.0 + 90.0 * (-t).exp(), rolls * shut(t, 4.6))
    });
    tape.done(0.5)
}

/// Pebbles down a slope.
pub fn pebbles() -> Clip {
    let mut tape = Tape::new(1.6);
    let mut draws = Noise(0x9EB1);
    let mut at = 0.0;
    for k in 0..12 {
        let hertz = 900.0 + 1_300.0 * unit(&mut draws);
        let quiet = 1.0 / (1.0 + 0.22 * k as f32);
        tape.add(at, 0.08, 0.5 - 0.06 * k as f32, |t| {
            sine(hertz, t) * struck(t, 0.001, 80.0) * quiet
        });
        at += 0.05 + 0.12 * unit(&mut draws);
    }
    tape.done(0.3)
}

/// A piece of metal at work somewhere in the station.
pub fn clank() -> Clip {
    let mut tape = Tape::new(2.6);
    for (k, hertz) in [173.0, 311.0, 467.0, 902.0].into_iter().enumerate() {
        tape.add(0.0, 2.2, -0.4, |t| {
            sine(hertz, t) * struck(t, 0.002, 2.6 + 1.7 * k as f32) / (1.0 + k as f32)
                * shut(t, 2.2)
        });
    }
    tape.echo(0.31, 0.4);
    tape.done(0.35)
}

/// The night over a world: the air itself, two notes far apart that lean on each other.
pub fn night() -> Clip {
    let long = 34.0;
    let mut tape = Tape::looped(long);
    for (k, n) in [50.0, 57.0, 69.0, 76.0].into_iter().enumerate() {
        let hertz = whole(note(n), long);
        let from = k as f32 * 7.5;
        tape.add(from, 14.0, k as f32 * 0.5 - 0.75, |t| {
            sine(hertz, t) * swell(t, 14.0).powi(2) / (1.0 + k as f32 * 0.7)
        });
    }
    tape.noise(291, 0.5, true, |t| {
        (700.0, 0.05 + 0.04 * sine(1.0 / long, t))
    });
    tape.done(0.35)
}
