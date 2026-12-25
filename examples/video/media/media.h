// Video, sound, thumbnails, waveforms and export for the editors in `examples/video` and `benchmarks/ui/editor-gpui`.
// All of it is AVFoundation. Nothing here knows of a user interface, and nothing calls back: whoever shows something asks
// for it, gets it or nothing, and `media_wait` returns when there is something new.
//
// Times are numbers of frames of the timeline. Functions can be called from any thread, except where it says otherwise.
#include <stdint.h>

typedef struct { int64_t number, of; } MediaRate; // 60/1 or 30000/1001 frames for each second

typedef struct {
    int64_t frames; // of the timeline
    MediaRate rate; // its own
    int32_t width, height;
    int32_t sound;
} MediaInfo;

typedef struct Media Media;
typedef struct MediaPlayer MediaPlayer;

// `length` frames of a file from its frame `from`, one piece after the other. Without a file, it is black and silent.
typedef struct { Media *media; int64_t from, length; } MediaPiece;
// A picture over the video: `points` has blue, green, red and opacity, multiplied, for each of width * height.
typedef struct { const uint8_t *points; int64_t width, height, from, length; double x, y; } MediaTitle;

// Begins to read a file and returns at once, so that many can be read at the same time. Thumbnails and sound levels are
// kept in the folder for caches of the user, and are there again the next time.
Media *media_open(const char *path, MediaRate timeline);
// Waits until it is known what is in it. To be called once, before everything else. Not 0 if it cannot be read; `error`
// says why then.
int32_t media_about(Media *media, MediaInfo *info, char *error, int64_t room);
void media_close(Media *media);

// A small picture of a frame as a CVPixelBuffer that belongs to the caller, or null until it is there. Only the ones that
// were asked for last are kept.
void *media_thumbnail(Media *media, int64_t frame);
// The loudest sound of each of `count` equal parts of the file, from 0 to 1. Returns 0 until all of it was read.
int32_t media_waveform(Media *media, float *into, int64_t count);

// Pictures are 420f: how light each point is, and the tint of each four.
// Only on the first thread.
MediaPlayer *media_player(MediaRate rate, int32_t width, int32_t height);
void media_player_close(MediaPlayer *player);
void media_player_set(MediaPlayer *player, const MediaPiece *pieces, int64_t count);
// Shows exactly this frame, as soon as it is decoded. If there are newer wishes by then, those in between are left out.
void media_player_seek(MediaPlayer *player, int64_t frame);
void media_player_play(MediaPlayer *player, int32_t yes);
// The frame that is heard and should be seen now.
int64_t media_player_now(MediaPlayer *player);
// The newest picture as a CVPixelBuffer that belongs to the caller, or null if there is none since the last call.
void *media_player_picture(MediaPlayer *player, int64_t *frame);
// Instead of `media_player_set`: pieces on several lanes, which are seen and heard at the same time, each where it says.
// Those of a lane come in their order and do not overlap. The first `seen` lanes show their pictures, one below the other in
// one picture that is so many times as high: whoever shows it puts them together. There can be 32 lanes.
typedef struct { Media *media; int64_t lane, at, from, length; } MediaPart;
void media_player_lanes(MediaPlayer *player, const MediaPart *parts, int64_t count, int64_t lanes, int64_t seen);
// How loud each lane is, from 0 to 1, also while it plays.
void media_player_loud(MediaPlayer *player, const double *loud, int64_t lanes);
// As `media_player_now`, but also where between two frames it is.
double media_player_time(MediaPlayer *player);
// How many frames were decoded, and how many seeks were answered.
void media_player_counts(MediaPlayer *player, int64_t *pictures, int64_t *seeks);

// Writes a video with the same pieces. Returns 0, or 1 with the reason in `error`. `progress` goes from 0 to 1.
int32_t media_export(const MediaPiece *pieces, int64_t count, const MediaTitle *title, MediaRate rate, int32_t width, int32_t height,
                     const char *path, _Atomic(double) *progress, char *error, int64_t room);

// The same next to everything else. The state is 0 while it runs, then 1, or 2 with the reason in `error`. Once it is not 0,
// the export is gone.
typedef struct MediaExport MediaExport;
MediaExport *media_export_start(const MediaPiece *pieces, int64_t count, const MediaTitle *title, MediaRate rate, int32_t width, int32_t height, const char *path);
int32_t media_export_state(MediaExport *running, double *progress, char *error, int64_t room);

// Text as points for a title, in white with a soft shadow. Free it with `media_free`.
uint8_t *media_letters(const char *text, double size, int64_t *width, int64_t *height);
void media_free(void *points);

// Sleeps until something is new: a picture, a thumbnail, a waveform. Returns 0 after `media_stop`.
int32_t media_wait(void);
void media_stop(void);
void media_release(void *pixel_buffer);

// For tests: writes a clip whose frames say which they are, and reads it back. The upper left corner has the number of the
// frame as 16 black or white fields, `color` is the rest, and there is a short tone at the start of each second.
int32_t media_make(const char *path, int64_t frames, MediaRate rate, int32_t width, int32_t height, uint32_t color, double tone, char *error, int64_t room);
int64_t media_number(void *pixel_buffer);
