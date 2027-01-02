// SPDX-FileCopyrightText: 2026 Zerosize Audio
// SPDX-License-Identifier: GPL-3.0-only

#include "fsvr_c_api.h"
#include "fsvr.h"
#include "patchfiles/patchfiles.h"

#include <cstring>
#include <vector>

struct FsvrDevice {
    fsvr::Device dev;
};

struct FsvrBank {
    fsvr::Bank bank;
};

static const std::vector<fsvr::Item>* items(const FsvrBank* b, int kind) {
    switch (kind) {
    case 0: return &b->bank.perfs;
    case 1: return &b->bank.voices;
    case 2: return &b->bank.fseqs;
    default: return nullptr;
    }
}

extern "C" {

FsvrDevice* fsvr_create(void) {
    return new FsvrDevice();
}

void fsvr_destroy(FsvrDevice* dev) {
    delete dev;
}

void fsvr_set_sample_rate(FsvrDevice* dev, double host_rate) {
    dev->dev.setSampleRate(host_rate);
}

double fsvr_sample_rate(const FsvrDevice* dev) {
    return dev->dev.sampleRate();
}

void fsvr_process(FsvrDevice* dev, float* out_l, float* out_r, int num_samples) {
    dev->dev.process(out_l, out_r, num_samples);
}

void fsvr_render(FsvrDevice* dev, float* out_l, float* out_r, int frames, const FsvrModulation* modulation) {
    dev->dev.render(out_l, out_r, frames, modulation);
}

int fsvr_read(FsvrDevice* dev, float* out_l, float* out_r, int num_samples) {
    return dev->dev.read(out_l, out_r, num_samples);
}

void fsvr_feed(FsvrDevice* dev, const float* l, const float* r, int frames) {
    dev->dev.feed(l, r, frames);
}

int fsvr_effect_type(const FsvrDevice* dev, int block) {
    return dev->dev.effectType(block);
}

void fsvr_set_gain(FsvrDevice* dev, double g) {
    dev->dev.setGain(g);
}

void fsvr_set_speed(FsvrDevice* dev, int speed) {
    dev->dev.setSpeed(speed);
}

void fsvr_set_filter_poly32(FsvrDevice* dev, int on) {
    dev->dev.setFilterPoly32(on != 0);
}

void fsvr_set_polyphony(FsvrDevice* dev, int voices) {
    dev->dev.setPolyphony(voices);
}

int fsvr_polyphony(const FsvrDevice* dev) {
    return dev->dev.polyphony();
}

void fsvr_set_bend14(FsvrDevice* dev, int on) {
    dev->dev.setBend14(on != 0);
}

void fsvr_set_cutoff_glide(FsvrDevice* dev, int on) {
    dev->dev.setCutoffGlide(on != 0);
}

void fsvr_set_fx_bypass(FsvrDevice* dev, int on) {
    dev->dev.setFxBypass(on != 0);
}

void fsvr_force_channel(FsvrDevice* dev, int channel) {
    dev->dev.forceChannel(channel);
}

void fsvr_send_midi(FsvrDevice* dev, const uint8_t* bytes, size_t len) {
    dev->dev.sendMidi(bytes, len);
}

size_t fsvr_next_midi_out(FsvrDevice* dev, uint8_t* out_buf, size_t cap) {
    std::vector<uint8_t> msg;
    if (!dev->dev.nextMidiOut(msg)) return 0;
    if (out_buf && cap >= msg.size()) {
        std::memcpy(out_buf, msg.data(), msg.size());
    }
    return msg.size();
}

void fsvr_set_echo_parameters(FsvrDevice* dev, int on) {
    dev->dev.setEchoParameters(on != 0);
}

void fsvr_all_notes_off(FsvrDevice* dev) {
    dev->dev.allNotesOff();
}

size_t fsvr_get_state(const FsvrDevice* dev, uint8_t* out_buf, size_t cap) {
    std::vector<uint8_t> state;
    dev->dev.getState(state);
    if (out_buf && cap >= state.size()) {
        std::memcpy(out_buf, state.data(), state.size());
    }
    return state.size();
}

int fsvr_set_state(FsvrDevice* dev, const uint8_t* data, size_t len) {
    return dev->dev.setState(data, len) ? 1 : 0;
}

int fsvr_load_rom(FsvrDevice* dev, const char* path) {
    return dev->dev.loadRom(path) ? 1 : 0;
}

int fsvr_rom_loaded(const FsvrDevice* dev) {
    return dev->dev.romLoaded() ? 1 : 0;
}

int fsvr_load_rom_performance(FsvrDevice* dev, int index) {
    return dev->dev.loadRomPerformance(index) ? 1 : 0;
}

int fsvr_load_rom_voice(FsvrDevice* dev, int part, int index) {
    return dev->dev.loadRomVoice(part, index) ? 1 : 0;
}

int fsvr_load_rom_fseq(FsvrDevice* dev, int number) {
    return dev->dev.loadRomFseq(number) ? 1 : 0;
}

int fsvr_load_syx(FsvrDevice* dev, const uint8_t* data, size_t len, int pick, int part) {
    return dev->dev.loadSyx(data, len, pick, part) ? 1 : 0;
}

FsvrBank* fsvr_bank_read(const uint8_t* data, size_t len) {
    try {
        return new FsvrBank{fsvr::readPatches(std::vector<uint8_t>(data, data + len), "")};
    } catch (...) {   // nothing may be thrown into Rust
        return nullptr;
    }
}

void fsvr_bank_destroy(FsvrBank* bank) {
    delete bank;
}

size_t fsvr_bank_count(const FsvrBank* bank, int kind) {
    const auto* list = items(bank, kind);
    return list ? list->size() : 0;
}

int fsvr_bank_item(const FsvrBank* bank, int kind, size_t index, FsvrItem* out) {
    const auto* list = items(bank, kind);
    if (!list || index >= list->size()) return 0;
    const fsvr::Item& it = (*list)[index];
    out->name = it.name.c_str();
    out->syx = it.syx.data();
    out->syx_len = it.syx.size();
    out->category = it.address && !it.fromDx ? it.category : -1;
    out->address = it.address;
    out->number = it.number;
    out->slot = it.slot;
    out->for_voice = it.ofVoice ? 1 : 0;
    std::memcpy(out->part_voice, it.partVoice, sizeof out->part_voice);
    out->fseq = it.fseq;
    return 1;
}

const char* fsvr_performance_name(const FsvrDevice* dev) {
    return dev->dev.performanceName();
}

const char* fsvr_voice_name(const FsvrDevice* dev, int part) {
    return dev->dev.voiceName(part);
}

int fsvr_algorithm(const FsvrDevice* dev, int part) {
    return dev->dev.algorithm(part);
}

int fsvr_part_active(const FsvrDevice* dev, int part) {
    return dev->dev.partActive(part) ? 1 : 0;
}

const char* fsvr_fseq_name(const FsvrDevice* dev) {
    return dev->dev.fseqName();
}

int fsvr_fseq_frames(const FsvrDevice* dev) {
    return dev->dev.fseqFrames();
}

int fsvr_fseq_frame(const FsvrDevice* dev, int step, uint8_t out_50[50]) {
    return dev->dev.fseqFrame(step, out_50) ? 1 : 0;
}

int fsvr_fseq_position(const FsvrDevice* dev) {
    return dev->dev.fseqPosition();
}

int fsvr_fseq_part(const FsvrDevice* dev) {
    return dev->dev.fseqPart();
}

void fsvr_operator_wave(const FsvrDevice* dev, int part, int op, float* out, int n) {
    dev->dev.operatorWave(part, op, out, n);
}

int fsvr_active_voices(const FsvrDevice* dev) {
    return dev->dev.activeVoices();
}

int fsvr_rendering_channels(const FsvrDevice* dev) {
    return dev->dev.renderingChannels();
}

void fsvr_levels(FsvrDevice* dev, float op_out[64], float part_out[4]) {
    float op[4][2][8] = {};
    float pt[4] = {};
    dev->dev.levels(op, pt);
    std::memcpy(op_out, op, sizeof(op));
    std::memcpy(part_out, pt, sizeof(pt));
}

int fsvr_effect_filter(const uint8_t* common, int at, int wide, const double* hz, int n, double* db) {
    return fsvr::Device::effectFilter(common, at, wide != 0, hz, n, db) ? 1 : 0;
}

int fsvr_effect_tail(const uint8_t* common, int block, int n, const double* hz, int bands, double* db, double* ms_out) {
    double ms = 0.0;
    bool ok = fsvr::Device::effectTail(common, block, n, hz, bands, db, ms);
    if (ms_out) *ms_out = ms;
    return ok ? 1 : 0;
}

const char* fsvr_simd(void) {
    return fsvr::Device::simd();
}

int fsvr_self_test(void) {
    return fsvr::Device::selfTest();
}

} // extern "C"
