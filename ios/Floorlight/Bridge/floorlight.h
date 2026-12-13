// The C ABI of floorlight's Rust core for the iOS app (ADR 0071).
// Implemented in crates/mobile/src/ffi.rs; crates/mobile/tests/header.rs keeps both in step.
//
// Rules:
// - call every fl_app_* function on the main thread, with the pointer fl_app_new
//   returned, until fl_app_free
// - strings are NUL-terminated UTF-8 and only borrowed for the call
// - the `wake` callback may come from any thread and must post fl_app_wake to the main
//   thread; all other callbacks come on the main thread, inside a call into Rust
// - a callback must not call any fl_app_* function synchronously (directly, or through a
//   UIKit side effect such as becomeFirstResponder posting keyboard notifications);
//   dispatch such work async. A nested call that still happens is queued until the
//   running call is done; one that returns a value gets a neutral answer (false, -1)

#ifndef FLOORLIGHT_H
#define FLOORLIGHT_H

#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

// fl_app_touch phase
#define FL_TOUCH_BEGAN 0
#define FL_TOUCH_MOVED 1
#define FL_TOUCH_ENDED 2
#define FL_TOUCH_CANCELLED 3

// fl_app_key key
#define FL_KEY_BACKSPACE 0
#define FL_KEY_ENTER 1
#define FL_KEY_TAB 2
#define FL_KEY_ESCAPE 3

// set_keyboard mode
#define FL_KEYBOARD_HIDDEN 0
#define FL_KEYBOARD_TEXT 1
#define FL_KEYBOARD_PASSWORD 2

// fl_app_set_phase phase (SwiftUI scenePhase)
#define FL_PHASE_ACTIVE 0
#define FL_PHASE_INACTIVE 1
#define FL_PHASE_BACKGROUND 2

// request_scan kind / fl_app_scanned kind
#define FL_SCAN_PAIRING_QR 0
#define FL_SCAN_ROOM 1

typedef struct FlApp FlApp;

typedef struct FlCallbacks {
    void *ctx;
    // draw a frame soon: unpause the display link
    void (*request_redraw)(void *ctx);
    // any thread: post fl_app_wake to the main thread
    void (*wake)(void *ctx);
    // show or hide the system keyboard (FL_KEYBOARD_*)
    void (*set_keyboard)(void *ctx, uint32_t mode);
    // store {"hub": …, "remote": …} in the Keychain; NULL deletes it
    void (*save_credentials)(void *ctx, const char *json);
    void (*open_url)(void *ctx, const char *url);
    void (*copy_text)(void *ctx, const char *text);
    // open a native scanner (FL_SCAN_*); answer with fl_app_scanned or fl_app_scan_failed
    void (*request_scan)(void *ctx, uint32_t kind);
} FlCallbacks;

// config_json: {"data_dir": "...", "locale": "de-DE", "device_name": "...",
//               "demo": false, "utc_offset_s": 3600, "hub": {"address": "...", "token": "...", "fingerprint": "..."},
//               "remote": {"ha_url": "...", "refresh_token": "...", "device": "<32 hex>"}}
// Returns NULL on a bad configuration (logged).
FlApp *fl_app_new(const char *config_json, FlCallbacks callbacks);
void fl_app_free(FlApp *app);

// the view's CAMetalLayer (alive until fl_app_free), drawable size in pixels, screen scale
void fl_app_attach_layer(FlApp *app, void *metal_layer, uint32_t width_px, uint32_t height_px, double scale);
void fl_app_resize(FlApp *app, uint32_t width_px, uint32_t height_px, double scale);
// safe-area insets in points
void fl_app_set_insets(FlApp *app, float top, float right, float bottom, float left);
// the system keyboard's height over the view in points (0 when hidden)
void fl_app_set_keyboard_inset(FlApp *app, float bottom);
// from the display link; false: pause it until request_redraw
bool fl_app_frame(FlApp *app);

// a touch in points; id stable per finger
void fl_app_touch(FlApp *app, uint64_t id, uint32_t phase, float x, float y);
void fl_app_text(FlApp *app, const char *utf8);
void fl_app_key(FlApp *app, uint32_t key);

void fl_app_wake(FlApp *app);
void fl_app_timer(FlApp *app);
// milliseconds until fl_app_timer is due, -1 for none; ask after every call
int64_t fl_app_next_wake_ms(FlApp *app);
void fl_app_set_phase(FlApp *app, uint32_t phase);

// a floorlight:// deep link (ADR 0073); true when understood
bool fl_app_open_url(FlApp *app, const char *url);
// a scanner's result: the QR payload, or RoomPlan's CapturedStructure JSON; len 0 means
// the user cancelled
void fl_app_scanned(FlApp *app, uint32_t kind, const uint8_t *bytes, size_t len);
// a scanner failed; utf8 is the platform's message for the user
void fl_app_scan_failed(FlApp *app, uint32_t kind, const char *utf8);
void fl_app_set_can_scan(FlApp *app, bool can_scan);

const char *fl_version(void);

#ifdef __cplusplus
}
#endif

#endif
