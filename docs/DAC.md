# DAC emulation

SETUP → DAC EMULATION, off by default, puts the FS1R's main output stage behind the engine: the converter and the analog circuit up to the output socket. Without it the plugin gives out the engine's own samples. The code is in `crates/eight-core/src/dac.rs`.

## The parts

Yamaha's service manual shows them:

- **Converter:** a Sanyo LC78834M, stereo, 18 bits, with 4× oversampling, running at 48 kHz. A second one feeds the individual outputs, which the plugin doesn't have.
- **Low-pass:** a third-order Sallen-Key filter, 3 × 6.8 kΩ with 1000 pF, 2700 pF and 150 pF.
- **After it:** a buffer (6.8 kΩ, 470 pF), the volume control, an amplifier (33 kΩ, 100 pF) and the socket (2 × 470 Ω, 2200 pF).
- **Coupling capacitors:** 3.3 µF into 47 kΩ and 22 µF into 10 kΩ.

Sanyo's datasheet for the converter is EN4838.

## What is modelled

| | Modelled | Source |
|---|---|---|
| Word | 18 bits. FSVR does this, also with the option off | Datasheet |
| Oversampling filter | Ripple of ±0.05 dB, dropping off from 21.5 kHz | The datasheet gives the order (43) and the ripple. The taps are worked out from those, and agree with its plot |
| Converter's hold at 192 kHz | -0.16 dB at 20 kHz | Calculated |
| Analog filters | -1.65 dB at 20 kHz | Calculated from the schematic |
| Coupling capacitors | -3 dB at about 1 Hz and 0.7 Hz | Calculated from the schematic |

Together, without the ripple and against 1 kHz:

| 5 kHz | 10 kHz | 15 kHz | 20 kHz |
|---|---|---|---|
| -0.09 dB | -0.38 dB | -0.90 dB | -1.81 dB |

The result has been checked against this calculation, not against a recording of a real FS1R.

## What is left out

- **Noise and distortion.** The datasheet has only limits: at least 96 dB of signal to noise, at most 0.08 % of distortion. A real chip may be much better, and the kind of distortion isn't given.
- **Images above 24 kHz.** The converter leaves some, at least 35 dB down before the analog filters.
- **Phase.** The converter's filter delays all frequencies alike. Here the whole path has the least delay that its response allows, so switching it on doesn't move the notes.
- **The volume control's own effect** on the treble, which depends on its position.

Switching fades for 20 ms.
