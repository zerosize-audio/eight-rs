// SPDX-FileCopyrightText: 2026 Zerosize Audio
// SPDX-License-Identifier: GPL-3.0-only

#pragma once
#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

typedef struct FsvrDevice FsvrDevice;

FsvrDevice* fsvr_create(void);
void fsvr_destroy(FsvrDevice* dev);

void fsvr_set_sample_rate(FsvrDevice* dev, double host_rate);
double fsvr_sample_rate(const FsvrDevice* dev);
void fsvr_process(FsvrDevice* dev, float* out_l, float* out_r, int num_samples);
void fsvr_set_gain(FsvrDevice* dev, double g);
void fsvr_set_speed(FsvrDevice* dev, int speed);
void fsvr_set_filter_poly32(FsvrDevice* dev, int on);
void fsvr_set_polyphony(FsvrDevice* dev, int voices);
int fsvr_polyphony(const FsvrDevice* dev);
void fsvr_set_bend14(FsvrDevice* dev, int on);
void fsvr_set_cutoff_glide(FsvrDevice* dev, int on);
void fsvr_set_fx_bypass(FsvrDevice* dev, int on);
void fsvr_force_channel(FsvrDevice* dev, int channel);

void fsvr_send_midi(FsvrDevice* dev, const uint8_t* bytes, size_t len);
size_t fsvr_next_midi_out(FsvrDevice* dev, uint8_t* out_buf, size_t cap);
void fsvr_set_echo_parameters(FsvrDevice* dev, int on);
void fsvr_all_notes_off(FsvrDevice* dev);

size_t fsvr_get_state(const FsvrDevice* dev, uint8_t* out_buf, size_t cap);
int fsvr_set_state(FsvrDevice* dev, const uint8_t* data, size_t len);

int fsvr_load_rom(FsvrDevice* dev, const char* path);
int fsvr_rom_loaded(const FsvrDevice* dev);
int fsvr_load_rom_performance(FsvrDevice* dev, int index);
int fsvr_load_rom_voice(FsvrDevice* dev, int part, int index);
int fsvr_load_rom_fseq(FsvrDevice* dev, int number);
int fsvr_load_syx(FsvrDevice* dev, const uint8_t* data, size_t len, int pick, int part);

const char* fsvr_performance_name(const FsvrDevice* dev);
const char* fsvr_voice_name(const FsvrDevice* dev, int part);
int fsvr_algorithm(const FsvrDevice* dev, int part);
int fsvr_part_active(const FsvrDevice* dev, int part);
const char* fsvr_fseq_name(const FsvrDevice* dev);
int fsvr_fseq_frames(const FsvrDevice* dev);
int fsvr_fseq_frame(const FsvrDevice* dev, int step, uint8_t out_50[50]);
int fsvr_fseq_position(const FsvrDevice* dev);
int fsvr_fseq_part(const FsvrDevice* dev);
void fsvr_operator_wave(const FsvrDevice* dev, int part, int op, float* out, int n);
int fsvr_active_voices(const FsvrDevice* dev);
int fsvr_rendering_channels(const FsvrDevice* dev);
void fsvr_levels(FsvrDevice* dev, float op_out[64], float part_out[4]);

int fsvr_effect_filter(const uint8_t* common, int at, int wide, const double* hz, int n, double* db);
int fsvr_effect_tail(const uint8_t* common, int block, int n, const double* hz, int bands, double* db, double* ms_out);

const char* fsvr_simd(void);
int fsvr_self_test(void);

#ifdef __cplusplus
}
#endif
