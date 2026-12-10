/*
 * Blocking playback of a rendered buffer through miniaudio.
 *
 * The whole piece is rendered before playback starts, so the device
 * callback only copies frames: it never waits on the synthesizer.
 *
 * Only playback is compiled in; miniaudio loads the system audio backend
 * (WASAPI, CoreAudio, PipeWire/PulseAudio/ALSA, ...) at run time, so no
 * audio headers or libraries are needed at build time.
 */

#define MA_NO_DECODING
#define MA_NO_ENCODING
#define MA_NO_GENERATION
#define MA_NO_RESOURCE_MANAGER
#define MA_NO_NODE_GRAPH
#define MA_NO_ENGINE
#define MINIAUDIO_IMPLEMENTATION
#include "miniaudio.h" /* on the include path, see build.rs */

#include <stdint.h>
#include <string.h>

typedef struct {
    const float *frames; /* interleaved stereo */
    ma_uint64 n_frames;
    ma_uint64 pos;
    ma_event done;
    ma_bool32 signalled;
} playback;

static void callback(ma_device *device, void *out, const void *in, ma_uint32 count) {
    playback *p = (playback *)device->pUserData;
    ma_uint64 left = p->n_frames - p->pos;
    ma_uint32 k = (ma_uint64)count < left ? count : (ma_uint32)left;
    (void)in;
    /* The output buffer is pre-silenced by miniaudio; copy what is left. */
    memcpy(out, p->frames + p->pos * 2, (size_t)k * 2 * sizeof(float));
    p->pos += k;
    /* Signal after one fully silent period, so the last frames have left
       the device buffer before the device is closed. */
    if (k == 0 && !p->signalled) {
        p->signalled = MA_TRUE;
        ma_event_signal(&p->done);
    }
}

/*
 * Play `n_frames` interleaved stereo f32 frames at `rate` Hz and return when
 * they have been played. `null_backend` != 0 uses miniaudio's null device
 * (real time, no sound), for tests. Returns 0 or a negative ma_result.
 */
int calliope_play(const float *frames, uint64_t n_frames, uint32_t rate, int null_backend) {
    playback p;
    ma_context context;
    ma_device device;
    ma_device_config config;
    ma_backend null_only[] = {ma_backend_null};
    ma_result r;

    memset(&p, 0, sizeof p);
    p.frames = frames;
    p.n_frames = n_frames;

    r = ma_context_init(null_backend ? null_only : NULL, null_backend ? 1 : 0, NULL, &context);
    if (r != MA_SUCCESS) return (int)r;

    config = ma_device_config_init(ma_device_type_playback);
    config.playback.format = ma_format_f32;
    config.playback.channels = 2;
    config.sampleRate = rate;
    config.dataCallback = callback;
    config.pUserData = &p;

    r = ma_device_init(&context, &config, &device);
    if (r != MA_SUCCESS) {
        ma_context_uninit(&context);
        return (int)r;
    }
    r = ma_event_init(&p.done);
    if (r == MA_SUCCESS) {
        r = ma_device_start(&device);
        if (r == MA_SUCCESS) ma_event_wait(&p.done);
        ma_event_uninit(&p.done);
    }
    ma_device_uninit(&device);
    ma_context_uninit(&context);
    return (int)r;
}

/* Human-readable text for a result code returned by calliope_play. */
const char *calliope_play_error(int result) {
    return ma_result_description((ma_result)result);
}
