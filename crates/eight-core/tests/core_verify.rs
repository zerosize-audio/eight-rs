// SPDX-FileCopyrightText: 2026 Zerosize Audio
// SPDX-License-Identifier: GPL-3.0-only

use std::time::Instant;

use eight_core::sysex::decode_algorithm;
use eight_core::{Fs1rState, FsvrDevice};

fn rms(buf: &[f32]) -> f64 {
    let sum: f64 = buf.iter().map(|&x| f64::from(x) * f64::from(x)).sum();
    (sum / buf.len().max(1) as f64).sqrt()
}

fn render_chord(dev: &mut FsvrDevice, notes: &[u8], frames: usize) -> (Vec<f32>, Vec<f32>) {
    for &n in notes {
        dev.send_note_on(0, n, 108);
    }
    let mut l = vec![0.0f32; frames];
    let mut r = vec![0.0f32; frames];
    dev.process(&mut l, &mut r);
    for &n in notes {
        dev.send_note_off(0, n);
    }
    (l, r)
}

#[test]
fn fsvr_upstream_selftest_passes() {
    let failures = FsvrDevice::self_test();
    assert_eq!(failures, 0, "FSVR upstream selfTest reported failures");
}

#[test]
fn deterministic_repeatability_and_note_range() {
    let state = Fs1rState::init_template(0);
    for note in [36u8, 66, 84] {
        let mut d1 = FsvrDevice::new();
        let mut d2 = FsvrDevice::new();
        d1.set_sample_rate(48_000.0);
        d2.set_sample_rate(48_000.0);
        assert!(d1.set_state(&state));
        assert!(d2.set_state(&state));

        let (l1, r1) = render_chord(&mut d1, &[note], 4096);
        let (l2, r2) = render_chord(&mut d2, &[note], 4096);
        assert_eq!(l1, l2, "left channel must be bit-identical for note {note}");
        assert_eq!(
            r1, r2,
            "right channel must be bit-identical for note {note}"
        );
        assert!(
            l1.iter().all(|x| x.is_finite()),
            "non-finite sample on note {note}"
        );
        let level = rms(&l1);
        assert!(level > 1e-3, "note {note} rendered silent (rms={level})");
    }
}

#[test]
fn state_roundtrip_and_sysex_edits_change_audio() {
    let mut d = FsvrDevice::new();
    d.set_sample_rate(48_000.0);
    let mut s = Fs1rState::init_template(1); // Formant Pad with filter active
    assert!(d.set_state(&s));

    // Roundtrip state bytes
    let bytes = d.get_state_bytes();
    let parsed = Fs1rState::from_sysex_stream(&bytes).expect("roundtrip parse failed");
    assert_eq!(parsed.perf_name(), s.perf_name());
    assert_eq!(parsed.voice(0, 0x2C), s.voice(0, 0x2C));

    let (base_l, _) = render_chord(&mut d, &[60], 4096);

    // Edit filter cutoff via real SysEx parameter change and verify audible delta
    let mut d2 = FsvrDevice::new();
    d2.set_sample_rate(48_000.0);
    assert!(d2.set_state(&s));
    let syx = s.set_voice(0, 0x57, 24); // lower filter cutoff dramatically
    d2.send_midi(&syx);
    let (dark_l, _) = render_chord(&mut d2, &[60], 4096);

    let diff: f64 = base_l
        .iter()
        .zip(dark_l.iter())
        .map(|(&a, &b)| (f64::from(a) - f64::from(b)).abs())
        .sum::<f64>()
        / base_l.len() as f64;
    assert!(
        diff > 1e-3,
        "SysEx filter cutoff edit did not change audio (diff={diff})"
    );
}

#[test]
fn init_templates_are_distinct_and_audible() {
    let mut renders = Vec::new();
    for i in 0..Fs1rState::INIT_TEMPLATE_COUNT {
        let mut d = FsvrDevice::new();
        d.set_sample_rate(48_000.0);
        let s = Fs1rState::init_template(i);
        assert!(d.set_state(&s));
        let (l, r) = render_chord(&mut d, &[60, 64, 67], 4096);
        assert!(rms(&l) > 1e-3 && rms(&r) > 1e-3, "template {i} is silent");
        renders.push(l);
    }
    for i in 0..renders.len() {
        for j in (i + 1)..renders.len() {
            let diff: f64 = renders[i]
                .iter()
                .zip(renders[j].iter())
                .map(|(&a, &b)| (f64::from(a) - f64::from(b)).abs())
                .sum::<f64>()
                / renders[i].len() as f64;
            assert!(diff > 1e-3, "templates {i} and {j} rendered identically");
        }
    }
}

#[test]
fn multi_rate_and_block_size_invariance() {
    let state = Fs1rState::init_template(0);
    for rate in [44_100.0, 48_000.0, 96_000.0, 192_000.0] {
        let mut d = FsvrDevice::new();
        d.set_sample_rate(rate);
        assert!(d.set_state(&state));
        let (l, r) = render_chord(&mut d, &[60, 67], 2048);
        assert!(l.iter().all(|x| x.is_finite()) && r.iter().all(|x| x.is_finite()));
        assert!(rms(&l) > 1e-3, "silent at sample rate {rate}");
    }

    // Variable block sizes at 48 kHz must match single contiguous block closely
    let mut d_ref = FsvrDevice::new();
    d_ref.set_sample_rate(48_000.0);
    assert!(d_ref.set_state(&state));
    let (ref_l, _) = render_chord(&mut d_ref, &[60], 1024);

    let mut d_var = FsvrDevice::new();
    d_var.set_sample_rate(48_000.0);
    assert!(d_var.set_state(&state));
    d_var.send_note_on(0, 60, 108);
    let mut var_l = Vec::with_capacity(1024);
    let mut rem = 1024usize;
    let sizes = [1usize, 7, 64, 128, 256, 512];
    let mut si = 0usize;
    while rem > 0 {
        let n = sizes[si % sizes.len()].min(rem);
        si += 1;
        let mut bl = vec![0.0f32; n];
        let mut br = vec![0.0f32; n];
        d_var.process(&mut bl, &mut br);
        var_l.extend_from_slice(&bl);
        rem -= n;
    }
    let max_err = ref_l
        .iter()
        .zip(var_l.iter())
        .map(|(&a, &b)| (a - b).abs())
        .fold(0.0f32, f32::max);
    assert!(
        max_err < 1e-5,
        "block-size invariance failed: max_err={max_err}"
    );
}

#[test]
fn all_88_algorithms_decode_with_carriers() {
    for alg in 0..88 {
        let topo = decode_algorithm(alg);
        assert_ne!(topo.carriers, 0, "algorithm {} has zero carriers", alg + 1);
    }
}

#[test]
fn polyphonic_realtime_benchmark() {
    let mut d = FsvrDevice::new();
    d.set_sample_rate(48_000.0);
    assert!(d.set_state(&Fs1rState::init_template(1))); // Formant pad + Filter + Hall2 + Symphonic
    for &n in &[48u8, 55, 60, 64, 67, 71] {
        d.send_note_on(0, n, 105);
    }
    let total_frames = 48_000usize * 2; // 2.0 seconds of 6-voice audio
    let block = 256usize;
    let mut l = vec![0.0f32; block];
    let mut r = vec![0.0f32; block];
    let start = Instant::now();
    for _ in 0..(total_frames / block) {
        d.process(&mut l, &mut r);
    }
    let elapsed = start.elapsed().as_secs_f64();
    let rt_x = 2.0 / elapsed.max(1e-9);
    eprintln!(
        "eight-core FSVR ({}) 6-voice polyphonic speed: {:.1}x RT",
        FsvrDevice::simd_name(),
        rt_x
    );
    assert!(
        rt_x >= 10.0 || cfg!(debug_assertions),
        "expected >= 10x RT in release, got {rt_x:.1}x"
    );
}
