// See media.h. Compiled with automatic reference counting.
#import <AVFoundation/AVFoundation.h>
#import <AppKit/AppKit.h>
#import <Accelerate/Accelerate.h>
#import <AudioToolbox/AudioToolbox.h>
#import <CoreImage/CoreImage.h>
#import <CommonCrypto/CommonDigest.h>
#import <UniformTypeIdentifiers/UniformTypeIdentifiers.h>
#include <pthread.h>
#include <sys/stat.h>
#include <stdatomic.h>
#include "media.h"

// ---- waiting ----

static pthread_mutex_t waiting = PTHREAD_MUTEX_INITIALIZER;
static pthread_cond_t changed = PTHREAD_COND_INITIALIZER;
static int64_t news = 0, seen = 0;
static bool stopped = false;

static void tell(void) {
    pthread_mutex_lock(&waiting);
    news += 1;
    pthread_cond_broadcast(&changed);
    pthread_mutex_unlock(&waiting);
}

int32_t media_wait(void) {
    pthread_mutex_lock(&waiting);
    while (news == seen && !stopped) pthread_cond_wait(&changed, &waiting);
    seen = news;
    int32_t goes_on = !stopped;
    pthread_mutex_unlock(&waiting);
    return goes_on;
}

void media_stop(void) {
    pthread_mutex_lock(&waiting);
    stopped = true;
    pthread_cond_broadcast(&changed);
    pthread_mutex_unlock(&waiting);
}

void media_release(void *pixel_buffer) { CVPixelBufferRelease(pixel_buffer); }
void media_free(void *points) { free(points); }

static int32_t fail(char *error, int64_t room, NSString *what, NSError *why) {
    snprintf(error, (size_t)room, "%s%s%s", what.UTF8String, why ? ": " : "", why ? why.localizedDescription.UTF8String : "");
    return 1;
}

// Exact: a frame of 30000/1001 a second is 1001/30000.
static CMTime at(int64_t frame, MediaRate rate) { return CMTimeMake(frame * rate.of, (int32_t)rate.number); }
static int64_t frame_at(CMTime time, MediaRate rate) {
    // To the nearest one, since times of a player are rounded.
    CMTime in = CMTimeConvertScale(time, (int32_t)rate.number * 100, kCMTimeRoundingMethod_RoundHalfAwayFromZero);
    int64_t each = rate.of * 100;
    return (in.value + each / 100) / each;
}

static NSMutableDictionary *surface_of(int32_t width, int32_t height) {
    NSMutableDictionary *all = [@{ (id)kCVPixelBufferPixelFormatTypeKey : @(kCVPixelFormatType_32BGRA),
                                   (id)kCVPixelBufferIOSurfacePropertiesKey : @{}, (id)kCVPixelBufferMetalCompatibilityKey : @YES } mutableCopy];
    if (width > 0) {
        all[(id)kCVPixelBufferWidthKey] = @(width);
        all[(id)kCVPixelBufferHeightKey] = @(height);
    }
    return all;
}

// ---- files ----

enum { THUMBNAILS = 512, AT_ONCE = 32, WAVES = 200, LANES = 32 };

@interface Thumbnail : NSObject
@property(nonatomic) CVPixelBufferRef picture;
@property(nonatomic) int64_t used;
@end
@implementation Thumbnail
- (void)dealloc { CVPixelBufferRelease(_picture); }
@end

struct Media {
    CFTypeRef asset, video, sound, folder, generator;
    MediaRate timeline;
    // What was made, by number of the frame, and what is being made.
    pthread_mutex_t lock;
    CFTypeRef thumbnails, wanted, queue, loading;
    int64_t clock;
    // The loudest sound of each hundredth of a second.
    float *waves;
    int64_t wave_count;
    bool waves_ready;
    atomic_bool closed;
    atomic_int users;
};

static AVURLAsset *asset_of(Media *media) { return (__bridge AVURLAsset *)media->asset; }

static void let_go(Media *media) {
    if (atomic_fetch_sub(&media->users, 1) != 1) return;
    for (CFTypeRef *each = &media->asset; each <= &media->generator; each++) if (*each) CFRelease(*each);
    CFRelease(media->thumbnails);
    CFRelease(media->wanted);
    CFRelease(media->queue);
    CFRelease(media->loading);
    pthread_mutex_destroy(&media->lock);
    free(media->waves);
    free(media);
}

void media_close(Media *media) {
    if (!media) return;
    atomic_store(&media->closed, true);
    let_go(media);
}

static CVPixelBufferRef buffer_of(CGImageRef image) {
    size_t width = CGImageGetWidth(image), height = CGImageGetHeight(image);
    CVPixelBufferRef buffer = NULL;
    CVPixelBufferCreate(NULL, width, height, kCVPixelFormatType_32BGRA, (__bridge CFDictionaryRef)surface_of(0, 0), &buffer);
    if (!buffer) return NULL;
    CVPixelBufferLockBaseAddress(buffer, 0);
    CGColorSpaceRef colors = CGColorSpaceCreateWithName(kCGColorSpaceSRGB);
    CGContextRef into = CGBitmapContextCreate(CVPixelBufferGetBaseAddress(buffer), width, height, 8, CVPixelBufferGetBytesPerRow(buffer), colors,
                                              (uint32_t)kCGImageAlphaPremultipliedFirst | (uint32_t)kCGBitmapByteOrder32Little);
    CGContextDrawImage(into, CGRectMake(0, 0, width, height), image);
    CGContextRelease(into);
    CGColorSpaceRelease(colors);
    CVPixelBufferUnlockBaseAddress(buffer, 0);
    return buffer;
}

// ---- what is kept between two starts ----

// ponytail: nothing takes old folders away. A thumbnail has about 5 KB; clean up by age if that ever matters.
static NSURL *folder_for(const char *path, MediaRate timeline) {
    struct stat about;
    if (stat(path, &about) != 0) return nil;
    // Another file under the same name has a folder of its own.
    NSData *name = [[NSString stringWithFormat:@"%@|%lld|%ld.%ld|%lld/%lld", @(path), about.st_size, about.st_mtimespec.tv_sec, about.st_mtimespec.tv_nsec,
                                               timeline.number, timeline.of] dataUsingEncoding:NSUTF8StringEncoding];
    uint8_t hash[CC_SHA256_DIGEST_LENGTH];
    CC_SHA256(name.bytes, (CC_LONG)name.length, hash);
    NSURL *caches = [NSFileManager.defaultManager URLsForDirectory:NSCachesDirectory inDomains:NSUserDomainMask].firstObject;
    NSURL *folder = [caches URLByAppendingPathComponent:[NSString stringWithFormat:@"amy-video/%016llx%016llx", *(uint64_t *)hash, *(uint64_t *)(hash + 8)]];
    // Without it, everything works, only slower.
    return [NSFileManager.defaultManager createDirectoryAtURL:folder withIntermediateDirectories:YES attributes:nil error:nil] ? folder : nil;
}

static NSURL *place_of(Media *media, NSNumber *frame) {
    return [(__bridge NSURL *)media->folder URLByAppendingPathComponent:[NSString stringWithFormat:@"%@.jpg", frame]];
}

static CVPixelBufferRef kept(Media *media, NSNumber *frame) {
    if (!media->folder) return NULL;
    CGImageSourceRef source = CGImageSourceCreateWithURL((__bridge CFURLRef)place_of(media, frame), NULL);
    CGImageRef image = source ? CGImageSourceCreateImageAtIndex(source, 0, NULL) : NULL;
    CVPixelBufferRef picture = image ? buffer_of(image) : NULL;
    if (image) CGImageRelease(image);
    if (source) CFRelease(source);
    return picture;
}

static void keep(Media *media, NSNumber *frame, CGImageRef image) {
    if (!media->folder) return;
    NSMutableData *bytes = [NSMutableData new];
    CGImageDestinationRef into = CGImageDestinationCreateWithData((__bridge CFMutableDataRef)bytes, (__bridge CFStringRef)UTTypeJPEG.identifier, 1, NULL);
    if (!into) return;
    CGImageDestinationAddImage(into, image, (__bridge CFDictionaryRef) @{ (id)kCGImageDestinationLossyCompressionQuality : @0.85 });
    if (CGImageDestinationFinalize(into)) [bytes writeToURL:place_of(media, frame) atomically:YES];
    CFRelease(into);
}

// Takes over the picture, which is NULL if there is none at this moment.
static void put_thumbnail(Media *media, NSNumber *frame, CVPixelBufferRef picture) {
    NSMutableDictionary<NSNumber *, Thumbnail *> *made = (__bridge id)media->thumbnails;
    Thumbnail *thumbnail = [Thumbnail new];
    thumbnail.picture = picture;
    pthread_mutex_lock(&media->lock);
    [(__bridge NSMutableOrderedSet *)media->wanted removeObject:frame];
    thumbnail.used = ++media->clock;
    made[frame] = thumbnail;
    if (made.count > THUMBNAILS) {
        // The quarter that nobody asked for longest goes.
        NSArray *old = [made keysSortedByValueUsingComparator:^(Thumbnail *a, Thumbnail *b) { return a.used < b.used ? NSOrderedAscending : NSOrderedDescending; }];
        [made removeObjectsForKeys:[old subarrayWithRange:NSMakeRange(0, THUMBNAILS / 4)]];
    }
    pthread_mutex_unlock(&media->lock);
    tell();
}

// Shows those of the frames that are kept, and returns the others.
static NSArray<NSNumber *> *show_kept(Media *media, NSArray<NSNumber *> *frames) {
    NSMutableArray<NSNumber *> *missing = [frames mutableCopy];
    dispatch_apply(frames.count, DISPATCH_APPLY_AUTO, ^(size_t i) {
        CVPixelBufferRef picture = atomic_load(&media->closed) ? NULL : kept(media, frames[i]);
        if (!picture) return;
        put_thumbnail(media, frames[i], picture);
        @synchronized(missing) { [missing removeObject:frames[i]]; }
    });
    return missing;
}

// Makes the thumbnails that were asked for, the newest wishes first. Many at once are several times faster than one after
// the other: each frame builds on those before it, and so they are decoded only once.
static void make_thumbnails(Media *media) {
    NSMutableOrderedSet<NSNumber *> *wanted = (__bridge id)media->wanted;
    AVAssetImageGenerator *generator = (__bridge id)media->generator;
    while (!atomic_load(&media->closed)) {
        @autoreleasepool {
            pthread_mutex_lock(&media->lock);
            NSUInteger count = MIN(wanted.count, (NSUInteger)AT_ONCE);
            NSArray<NSNumber *> *newest = [wanted.array subarrayWithRange:NSMakeRange(wanted.count - count, count)];
            pthread_mutex_unlock(&media->lock);
            if (count == 0) break;
            NSMutableArray<NSValue *> *moments = [NSMutableArray new];
            for (NSNumber *frame in [show_kept(media, newest) sortedArrayUsingSelector:@selector(compare:)])
                [moments addObject:[NSValue valueWithCMTime:at(frame.longLongValue, media->timeline)]];
            if (moments.count == 0) continue;
            dispatch_group_t all = dispatch_group_create();
            for (NSUInteger i = 0; i < moments.count; i++) dispatch_group_enter(all);
            [generator generateCGImagesAsynchronouslyForTimes:moments
                                            completionHandler:^(CMTime asked, CGImageRef image, CMTime actual, AVAssetImageGeneratorResult result, NSError *why) {
                (void)actual, (void)result, (void)why;
                NSNumber *frame = @(frame_at(asked, media->timeline));
                put_thumbnail(media, frame, image ? buffer_of(image) : NULL);
                if (image) keep(media, frame, image);
                dispatch_group_leave(all);
            }];
            dispatch_group_wait(all, DISPATCH_TIME_FOREVER);
        }
    }
}

// Whatever was seen the last time is there before the window asks.
static void show_all_kept(Media *media) {
    @autoreleasepool {
        NSMutableArray<NSNumber *> *frames = [NSMutableArray new];
        for (NSString *name in [NSFileManager.defaultManager contentsOfDirectoryAtPath:((__bridge NSURL *)media->folder).path error:nil])
            if ([name hasSuffix:@".jpg"] && frames.count < THUMBNAILS / 4) [frames addObject:@(name.longLongValue)];
        show_kept(media, frames);
    }
}

void *media_thumbnail(Media *media, int64_t frame) {
    @autoreleasepool {
        NSMutableDictionary<NSNumber *, Thumbnail *> *made = (__bridge id)media->thumbnails;
        NSMutableOrderedSet<NSNumber *> *wanted = (__bridge id)media->wanted;
        pthread_mutex_lock(&media->lock);
        Thumbnail *found = made[@(frame)];
        CVPixelBufferRef picture = NULL;
        bool start = false;
        if (found) {
            found.used = ++media->clock;
            picture = found.picture ? CVPixelBufferRetain(found.picture) : NULL;
        } else {
            start = wanted.count == 0;
            [wanted removeObject:@(frame)];
            [wanted addObject:@(frame)];
            // Whoever scrolls quickly does not care for what was passed long ago.
            if (wanted.count > THUMBNAILS / 4) [wanted removeObjectAtIndex:0];
        }
        pthread_mutex_unlock(&media->lock);
        if (start) {
            atomic_fetch_add(&media->users, 1);
            dispatch_async((__bridge dispatch_queue_t)media->queue, ^{ make_thumbnails(media); let_go(media); });
        }
        return picture;
    }
}

// ---- sound ----

static NSDictionary *plain_sound(void) {
    return @{ AVFormatIDKey : @(kAudioFormatLinearPCM), AVSampleRateKey : @48000, AVNumberOfChannelsKey : @1, AVLinearPCMBitDepthKey : @32,
              AVLinearPCMIsFloatKey : @YES, AVLinearPCMIsBigEndianKey : @NO, AVLinearPCMIsNonInterleaved : @NO };
}

typedef struct { float *all; int64_t count, sample, rate; } Waves;

// The loudest of each hundredth of a second, whatever the channel.
static void measure(Waves *waves, const float *samples, int64_t left, int64_t channels) {
    while (left > 0) {
        int64_t wave = waves->sample * WAVES / waves->rate;
        if (wave >= waves->count) return;
        int64_t length = MIN(left, ((wave + 1) * waves->rate + WAVES - 1) / WAVES - waves->sample);
        float most = 0;
        vDSP_maxmgv(samples, 1, &most, (vDSP_Length)(length * channels));
        waves->all[wave] = MAX(waves->all[wave], MIN(most, 1.0f));
        samples += length * channels;
        waves->sample += length;
        left -= length;
    }
}

// About eight times faster than an AVAssetReader, but not for every kind of file.
static bool read_file(Media *media, Waves *waves) {
    ExtAudioFileRef file = NULL;
    if (ExtAudioFileOpenURL((__bridge CFURLRef)asset_of(media).URL, &file) != noErr) return false;
    AudioStreamBasicDescription own = { 0 };
    UInt32 size = sizeof(own);
    ExtAudioFileGetProperty(file, kExtAudioFileProperty_FileDataFormat, &size, &own);
    UInt32 channels = own.mChannelsPerFrame, each = channels * (UInt32)sizeof(float), room = 1 << 16;
    AudioStreamBasicDescription plain = { own.mSampleRate, kAudioFormatLinearPCM, kAudioFormatFlagIsFloat | kAudioFormatFlagIsPacked, each, 1, each, channels, 32, 0 };
    bool good = own.mSampleRate >= WAVES && channels > 0 && ExtAudioFileSetProperty(file, kExtAudioFileProperty_ClientDataFormat, sizeof(plain), &plain) == noErr;
    float *samples = good ? malloc((size_t)room * each) : NULL;
    waves->rate = (int64_t)own.mSampleRate;
    while (good && !atomic_load(&media->closed)) {
        UInt32 count = room;
        AudioBufferList into = { 1, { { channels, room * each, samples } } };
        good = ExtAudioFileRead(file, &count, &into) == noErr;
        if (count == 0) break;
        measure(waves, samples, count, channels);
    }
    free(samples);
    ExtAudioFileDispose(file);
    return good;
}

static bool read_track(Media *media, Waves *waves) {
    AVAssetReader *reader = [AVAssetReader assetReaderWithAsset:asset_of(media) error:nil];
    AVAssetReaderTrackOutput *output = [AVAssetReaderTrackOutput assetReaderTrackOutputWithTrack:(__bridge AVAssetTrack *)media->sound outputSettings:plain_sound()];
    if (!reader || ![reader canAddOutput:output]) return false;
    waves->rate = 48000;
    [reader addOutput:output];
    [reader startReading];
    CMSampleBufferRef part;
    while (!atomic_load(&media->closed) && (part = [output copyNextSampleBuffer])) {
        CMBlockBufferRef block = CMSampleBufferGetDataBuffer(part);
        size_t length = 0;
        char *bytes = NULL;
        if (block && CMBlockBufferGetDataPointer(block, 0, NULL, &length, &bytes) == noErr) measure(waves, (const float *)bytes, (int64_t)(length / sizeof(float)), 1);
        CFRelease(part);
    }
    return reader.status == AVAssetReaderStatusCompleted;
}

static void read_waves(Media *media) {
    @autoreleasepool {
        int64_t count = (int64_t)(CMTimeGetSeconds(asset_of(media).duration) * WAVES) + 1;
        Waves waves = { calloc((size_t)count, sizeof(float)), count, 0, 0 };
        bool whole = read_file(media, &waves);
        if (!whole) {
            waves.sample = 0;
            memset(waves.all, 0, (size_t)count * sizeof(float));
            whole = read_track(media, &waves);
        }
        if (atomic_load(&media->closed)) { free(waves.all); return; }
        if (whole && media->folder) {
            NSURL *place = [(__bridge NSURL *)media->folder URLByAppendingPathComponent:@"waves"];
            [[NSData dataWithBytes:waves.all length:(NSUInteger)count * sizeof(float)] writeToURL:place atomically:YES];
        }
        pthread_mutex_lock(&media->lock);
        media->waves = waves.all;
        media->wave_count = count;
        media->waves_ready = true;
        pthread_mutex_unlock(&media->lock);
        tell();
    }
}

int32_t media_waveform(Media *media, float *into, int64_t count) {
    memset(into, 0, (size_t)count * sizeof(float));
    if (!media->sound) return 1;
    pthread_mutex_lock(&media->lock);
    bool ready = media->waves_ready;
    if (ready) {
        for (int64_t i = 0; i < count; i++) {
            int64_t from = i * media->wave_count / count, to = MAX((i + 1) * media->wave_count / count, from + 1);
            for (int64_t j = from; j < MIN(to, media->wave_count); j++) into[i] = MAX(into[i], media->waves[j]);
        }
    }
    pthread_mutex_unlock(&media->lock);
    return ready;
}

// ---- opening ----

Media *media_open(const char *path, MediaRate timeline) {
    @autoreleasepool {
        AVURLAsset *asset = [AVURLAsset URLAssetWithURL:[NSURL fileURLWithPath:@(path)] options:@{ AVURLAssetPreferPreciseDurationAndTimingKey : @YES }];
        Media *media = calloc(1, sizeof(Media));
        pthread_mutex_init(&media->lock, NULL);
        atomic_init(&media->users, 1);
        media->timeline = timeline;
        media->asset = CFBridgingRetain(asset);
        media->folder = CFBridgingRetain(folder_for(path, timeline));
        media->thumbnails = CFBridgingRetain([NSMutableDictionary new]);
        media->wanted = CFBridgingRetain([NSMutableOrderedSet new]);
        media->queue = CFBridgingRetain(dispatch_queue_create("thumbnails", dispatch_queue_attr_make_with_qos_class(NULL, QOS_CLASS_USER_INITIATED, 0)));
        dispatch_group_t loading = dispatch_group_create();
        media->loading = CFBridgingRetain(loading);
        dispatch_group_enter(loading);
        [asset loadValuesAsynchronouslyForKeys:@[ @"tracks", @"duration" ] completionHandler:^{ dispatch_group_leave(loading); }];
        if (media->folder) {
            NSData *waves = [NSData dataWithContentsOfURL:[(__bridge NSURL *)media->folder URLByAppendingPathComponent:@"waves"]];
            if (waves.length >= sizeof(float)) {
                media->wave_count = (int64_t)(waves.length / sizeof(float));
                media->waves = malloc(waves.length);
                memcpy(media->waves, waves.bytes, waves.length);
                media->waves_ready = true;
            }
            atomic_fetch_add(&media->users, 1);
            dispatch_async(dispatch_get_global_queue(QOS_CLASS_USER_INITIATED, 0), ^{ show_all_kept(media); let_go(media); });
        }
        return media;
    }
}

int32_t media_about(Media *media, MediaInfo *info, char *error, int64_t room) {
    @autoreleasepool {
        dispatch_group_wait((__bridge dispatch_group_t)media->loading, DISPATCH_TIME_FOREVER);
        AVURLAsset *asset = asset_of(media);
        NSError *why = nil;
        if ([asset statusOfValueForKey:@"tracks" error:&why] != AVKeyValueStatusLoaded) return fail(error, room, @"cannot read the video", why);
#pragma clang diagnostic push
#pragma clang diagnostic ignored "-Wdeprecated-declarations"
        AVAssetTrack *video = [asset tracksWithMediaType:AVMediaTypeVideo].firstObject;
        AVAssetTrack *sound = [asset tracksWithMediaType:AVMediaTypeAudio].firstObject;
#pragma clang diagnostic pop
        if (!video && !sound) return fail(error, room, @"there is no video and no sound in it", nil);
        media->video = video ? CFBridgingRetain(video) : NULL;
        media->sound = sound ? CFBridgingRetain(sound) : NULL;
        AVAssetImageGenerator *generator = [AVAssetImageGenerator assetImageGeneratorWithAsset:asset];
        generator.appliesPreferredTrackTransform = YES;
        generator.maximumSize = CGSizeMake(192, 108);
        // A thumbnail can be a few frames off. That is what makes it quick.
        generator.requestedTimeToleranceBefore = CMTimeMake(1, 4);
        generator.requestedTimeToleranceAfter = CMTimeMake(1, 4);
        media->generator = CFBridgingRetain(generator);
        CMTime each = video ? video.minFrameDuration : kCMTimeInvalid;
        *info = (MediaInfo){
            .frames = frame_at((video ?: sound).timeRange.duration, media->timeline),
            .rate = CMTIME_IS_NUMERIC(each) && each.value > 0 ? (MediaRate){ each.timescale, each.value } : (MediaRate){ 0, 1 },
            .width = (int32_t)video.naturalSize.width, .height = (int32_t)video.naturalSize.height, .sound = sound != nil,
        };
        if (sound && !media->waves_ready) {
            atomic_fetch_add(&media->users, 1);
            dispatch_async(dispatch_get_global_queue(QOS_CLASS_USER_INITIATED, 0), ^{ read_waves(media); let_go(media); });
        }
        return 0;
    }
}

// ---- one video out of many pieces ----

static AVMutableComposition *compose(const MediaPiece *pieces, int64_t count, MediaRate rate, NSError **why) {
    AVMutableComposition *all = [AVMutableComposition composition];
    AVMutableCompositionTrack *video = [all addMutableTrackWithMediaType:AVMediaTypeVideo preferredTrackID:kCMPersistentTrackID_Invalid];
    AVMutableCompositionTrack *sound = [all addMutableTrackWithMediaType:AVMediaTypeAudio preferredTrackID:kCMPersistentTrackID_Invalid];
    int64_t frame = 0;
    for (int64_t i = 0; i < count; i++) {
        MediaPiece piece = pieces[i];
        CMTimeRange range = CMTimeRangeFromTimeToTime(at(piece.from, rate), at(piece.from + piece.length, rate));
        CMTime start = at(frame, rate);
        frame += piece.length;
        CMTimeRange room = CMTimeRangeMake(start, CMTimeSubtract(at(frame, rate), start));
        if (!piece.media) {
            [video insertEmptyTimeRange:room];
            [sound insertEmptyTimeRange:room];
            continue;
        }
        if (![video insertTimeRange:range ofTrack:(__bridge AVAssetTrack *)piece.media->video atTime:start error:why]) return nil;
        // Sound may end a little earlier than the video.
        AVAssetTrack *own = (__bridge AVAssetTrack *)piece.media->sound;
        CMTimeRange heard = own ? CMTimeRangeGetIntersection(range, own.timeRange) : kCMTimeRangeZero;
        if (!own || CMTIMERANGE_IS_EMPTY(heard)) {
            [sound insertEmptyTimeRange:room];
        } else if (![sound insertTimeRange:heard ofTrack:own atTime:CMTimeAdd(start, CMTimeSubtract(heard.start, range.start)) error:why]) {
            return nil;
        }
    }
    return all;
}

// How a clip gets into a video of another size: turned as it was recorded, as large as it fits, and in the middle.
static CGAffineTransform fit(const Media *media, int32_t width, int32_t height) {
#pragma clang diagnostic push
#pragma clang diagnostic ignored "-Wdeprecated-declarations"
    AVAssetTrack *video = (__bridge AVAssetTrack *)media->video;
    CGAffineTransform turn = video.preferredTransform;
    CGRect box = CGRectApplyAffineTransform((CGRect){ CGPointZero, video.naturalSize }, turn);
#pragma clang diagnostic pop
    double scale = MIN(width / box.size.width, height / box.size.height);
    CGAffineTransform place = CGAffineTransformConcat(turn, CGAffineTransformMakeTranslation(-box.origin.x, -box.origin.y));
    place = CGAffineTransformConcat(place, CGAffineTransformMakeScale(scale, scale));
    return CGAffineTransformConcat(place, CGAffineTransformMakeTranslation((width - box.size.width * scale) / 2, (height - box.size.height * scale) / 2));
}

// Each frame of the timeline, whatever the rate and the size of a clip.
static AVMutableVideoComposition *lay_out(AVMutableComposition *all, const MediaPiece *pieces, int64_t count, MediaRate rate, int32_t width, int32_t height) {
#pragma clang diagnostic push
#pragma clang diagnostic ignored "-Wdeprecated-declarations"
    AVAssetTrack *video = [all tracksWithMediaType:AVMediaTypeVideo].firstObject;
#pragma clang diagnostic pop
    AVMutableVideoCompositionLayerInstruction *layer = [AVMutableVideoCompositionLayerInstruction videoCompositionLayerInstructionWithAssetTrack:video];
    int64_t frame = 0;
    for (int64_t i = 0; i < count; frame += pieces[i++].length)
        if (pieces[i].media) [layer setTransform:fit(pieces[i].media, width, height) atTime:at(frame, rate)];
    AVMutableVideoCompositionInstruction *instruction = [AVMutableVideoCompositionInstruction videoCompositionInstruction];
    instruction.timeRange = CMTimeRangeMake(kCMTimeZero, at(frame, rate));
    instruction.layerInstructions = @[ layer ];
    AVMutableVideoComposition *layout = [AVMutableVideoComposition videoComposition];
    layout.instructions = @[ instruction ];
    layout.frameDuration = at(1, rate);
    layout.renderSize = CGSizeMake(width, height);
    return layout;
}

// ---- several lanes at the same time ----

// Lanes below `seen` have a track for their pictures, and every lane has one for its sound. `ids` gets those of the sound.
static AVMutableComposition *weave(const MediaPart *parts, int64_t count, int64_t lanes, int64_t seen, MediaRate rate, AVMutableVideoComposition *layout, int32_t width, int32_t height, CMPersistentTrackID *ids) {
    AVMutableComposition *all = [AVMutableComposition composition];
    NSMutableArray *layers = [NSMutableArray new];
    int64_t end = 0;
    for (int64_t i = 0; i < count; i++) end = MAX(end, parts[i].at + parts[i].length);
    for (int64_t lane = 0; lane < lanes; lane++) {
        AVMutableCompositionTrack *video = nil, *sound = nil;
        AVMutableVideoCompositionLayerInstruction *layer = nil;
        ids[lane] = kCMPersistentTrackID_Invalid;
        for (int64_t i = 0; i < count; i++) {
            MediaPart part = parts[i];
            if (part.lane != lane || !part.media || part.length <= 0) continue;
            CMTimeRange range = CMTimeRangeFromTimeToTime(at(part.from, rate), at(part.from + part.length, rate));
            CMTime start = at(part.at, rate);
            AVAssetTrack *picture = (__bridge AVAssetTrack *)part.media->video, *heard = (__bridge AVAssetTrack *)part.media->sound;
            if (lane < seen && picture) {
                if (!video) {
                    video = [all addMutableTrackWithMediaType:AVMediaTypeVideo preferredTrackID:kCMPersistentTrackID_Invalid];
                    layer = [AVMutableVideoCompositionLayerInstruction videoCompositionLayerInstructionWithAssetTrack:video];
                    [layers addObject:layer];
                }
                CMTime last = CMTimeRangeGetEnd(video.timeRange);
                if (CMTIME_COMPARE_INLINE(last, <, start)) [video insertEmptyTimeRange:CMTimeRangeFromTimeToTime(last, start)];
                [video insertTimeRange:range ofTrack:picture atTime:start error:nil];
                [layer setTransform:CGAffineTransformConcat(fit(part.media, width, height), CGAffineTransformMakeTranslation(0, lane * height)) atTime:start];
            }
            CMTimeRange there = heard ? CMTimeRangeGetIntersection(range, heard.timeRange) : kCMTimeRangeZero;
            if (CMTIMERANGE_IS_EMPTY(there)) continue;
            if (!sound) {
                sound = [all addMutableTrackWithMediaType:AVMediaTypeAudio preferredTrackID:kCMPersistentTrackID_Invalid];
                ids[lane] = sound.trackID;
            }
            CMTime last = CMTimeRangeGetEnd(sound.timeRange);
            if (CMTIME_COMPARE_INLINE(last, <, start)) [sound insertEmptyTimeRange:CMTimeRangeFromTimeToTime(last, start)];
            [sound insertTimeRange:there ofTrack:heard atTime:start error:nil];
        }
    }
    AVMutableVideoCompositionInstruction *instruction = [AVMutableVideoCompositionInstruction videoCompositionInstruction];
    instruction.timeRange = CMTimeRangeMake(kCMTimeZero, at(end, rate));
    instruction.layerInstructions = layers;
    layout.instructions = @[ instruction ];
    layout.frameDuration = at(1, rate);
    layout.renderSize = CGSizeMake(width, height * seen);
    return all;
}

// ---- the preview ----

struct MediaPlayer {
    CFTypeRef player, output;
    MediaRate rate;
    int32_t width, height;
    // The frame that is wanted, the one that is being looked for, and the one that was shown last.
    int64_t wanted, sought, shown;
    bool seeking, plays, fresh;
    int64_t pictures, seeks;
    // Which track of the video that plays has the sound of a lane, and how loud it is.
    CMPersistentTrackID ids[LANES];
    double loud[LANES];
    int64_t lanes;
};

static AVPlayer *player_of(MediaPlayer *player) { return (__bridge AVPlayer *)player->player; }

MediaPlayer *media_player(MediaRate rate, int32_t width, int32_t height) {
    MediaPlayer *own = calloc(1, sizeof(MediaPlayer));
    own->rate = rate;
    own->width = width;
    own->height = height;
    own->shown = own->sought = -1;
    AVPlayer *player = [AVPlayer new];
    player.actionAtItemEnd = AVPlayerActionAtItemEndPause;
    player.automaticallyWaitsToMinimizeStalling = NO;
    own->player = CFBridgingRetain(player);
    return own;
}

void media_player_close(MediaPlayer *player) {
    if (!player) return;
    [player_of(player) pause];
    [player_of(player) replaceCurrentItemWithPlayerItem:nil];
    CFRelease(player->player);
    if (player->output) CFRelease(player->output);
    player->player = player->output = NULL;
    // ponytail: these few bytes stay, because an answer to a seek may still be on its way to them
}

static void seek_on(MediaPlayer *own) {
    if (own->seeking || own->plays || !own->player || !player_of(own).currentItem) return;
    if (own->sought == own->wanted) return;
    own->seeking = true;
    own->sought = own->wanted;
    // The middle of a frame, so that no rounding can lead to the one before.
    CMTime middle = CMTimeMake(own->sought * own->rate.of * 2 + own->rate.of, (int32_t)own->rate.number * 2);
    [player_of(own) seekToTime:middle toleranceBefore:kCMTimeZero toleranceAfter:kCMTimeZero completionHandler:^(BOOL __unused finished) {
        dispatch_async(dispatch_get_main_queue(), ^{
            own->seeking = false;
            own->seeks += 1;
            // Something newer may have been asked for in the meantime.
            seek_on(own);
            tell();
        });
    }];
}

static void show(MediaPlayer *own, AVPlayerItem *item, int32_t height) {
    if (own->output) CFRelease(own->output);
    NSMutableDictionary *kind = surface_of(own->width, height);
    kind[(id)kCVPixelBufferPixelFormatTypeKey] = @(kCVPixelFormatType_420YpCbCr8BiPlanarFullRange);
    AVPlayerItemVideoOutput *output = [[AVPlayerItemVideoOutput alloc] initWithPixelBufferAttributes:kind];
    output.suppressesPlayerRendering = YES;
    own->output = CFBridgingRetain(output);
    [item addOutput:output];
    [player_of(own) replaceCurrentItemWithPlayerItem:item];
    own->sought = own->shown = -1;
    own->seeking = false;
    if (own->plays) media_player_play(own, 1); else seek_on(own);
}

void media_player_set(MediaPlayer *own, const MediaPiece *pieces, int64_t count) {
    @autoreleasepool {
        NSError *why = nil;
        AVMutableComposition *all = compose(pieces, count, own->rate, &why);
        AVPlayerItem *item = all && count > 0 ? [AVPlayerItem playerItemWithAsset:[all copy]] : nil;
        // Clips with the shape of the video are only scaled, which the output does on the way.
        bool other = false;
        for (int64_t i = 0; i < count; i++) {
            if (!pieces[i].media) continue;
            CGAffineTransform place = fit(pieces[i].media, own->width, own->height);
            other = other || place.b != 0 || place.a <= 0 || fabs(place.tx) >= 0.5 || fabs(place.ty) >= 0.5;
        }
        if (item && other) item.videoComposition = lay_out(all, pieces, count, own->rate, own->width, own->height);
        own->lanes = 0;
        show(own, item, own->height);
    }
}

static void mix(MediaPlayer *own) {
    AVMutableAudioMix *all = [AVMutableAudioMix audioMix];
    NSMutableArray *each = [NSMutableArray new];
    for (int64_t i = 0; i < own->lanes; i++) {
        if (own->ids[i] == kCMPersistentTrackID_Invalid) continue;
        AVMutableAudioMixInputParameters *one = [AVMutableAudioMixInputParameters audioMixInputParameters];
        one.trackID = own->ids[i];
        [one setVolume:(float)own->loud[i] atTime:kCMTimeZero];
        [each addObject:one];
    }
    all.inputParameters = each;
    player_of(own).currentItem.audioMix = all;
}

void media_player_lanes(MediaPlayer *own, const MediaPart *parts, int64_t count, int64_t lanes, int64_t seen) {
    @autoreleasepool {
        own->lanes = MIN(lanes, LANES);
        AVMutableVideoComposition *layout = [AVMutableVideoComposition videoComposition];
        AVMutableComposition *all = weave(parts, count, own->lanes, seen, own->rate, layout, own->width, own->height, own->ids);
        AVPlayerItem *item = all.tracks.count > 0 ? [AVPlayerItem playerItemWithAsset:[all copy]] : nil;
        if (((AVMutableVideoCompositionInstruction *)layout.instructions.firstObject).layerInstructions.count > 0) item.videoComposition = layout;
        show(own, item, own->height * (int32_t)seen);
        mix(own);
    }
}

void media_player_loud(MediaPlayer *own, const double *loud, int64_t lanes) {
    @autoreleasepool {
        for (int64_t i = 0; i < MIN(lanes, LANES); i++) own->loud[i] = loud[i];
        mix(own);
    }
}

double media_player_time(MediaPlayer *own) {
    if (!own->plays || player_of(own).timeControlStatus != AVPlayerTimeControlStatusPlaying) return (double)own->wanted;
    double frame = CMTimeGetSeconds(player_of(own).currentTime) * (double)own->rate.number / (double)own->rate.of;
    own->wanted = MAX((int64_t)frame, own->wanted);
    return MAX(frame, (double)own->wanted);
}

void media_player_seek(MediaPlayer *own, int64_t frame) {
    own->wanted = frame;
    if (own->plays) { own->plays = false; [player_of(own) pause]; own->sought = -1; }
    seek_on(own);
}

void media_player_play(MediaPlayer *own, int32_t yes) {
    AVPlayer *player = player_of(own);
    if (yes) {
        own->plays = true;
        own->sought = -1;
        [player seekToTime:at(own->wanted, own->rate) toleranceBefore:kCMTimeZero toleranceAfter:kCMTimeZero completionHandler:^(BOOL __unused finished) {
            dispatch_async(dispatch_get_main_queue(), ^{ if (own->plays && own->player) [player_of(own) play]; tell(); });
        }];
    } else if (own->plays) {
        own->wanted = media_player_now(own);
        own->plays = false;
        [player pause];
        own->sought = -1;
        seek_on(own);
    }
}

int64_t media_player_now(MediaPlayer *own) {
    if (!own->plays || player_of(own).timeControlStatus != AVPlayerTimeControlStatusPlaying) return own->wanted;
    // The frame that has begun, not the nearest one.
    CMTime in = CMTimeConvertScale(player_of(own).currentTime, (int32_t)own->rate.number, kCMTimeRoundingMethod_RoundTowardNegativeInfinity);
    own->wanted = MAX(in.value / own->rate.of, own->wanted);
    return own->wanted;
}

void *media_player_picture(MediaPlayer *own, int64_t *frame) {
    @autoreleasepool {
        AVPlayerItemVideoOutput *output = (__bridge AVPlayerItemVideoOutput *)own->output;
        AVPlayer *player = player_of(own);
        if (!output || !player.currentItem || (own->seeking && !own->plays)) return NULL;
        CMTime now = own->plays ? [output itemTimeForHostTime:CACurrentMediaTime()] : player.currentTime;
        if (!CMTIME_IS_NUMERIC(now) || ![output hasNewPixelBufferForItemTime:now]) {
            // After a seek, the picture may come a moment later than the answer.
            return NULL;
        }
        CMTime shown = kCMTimeInvalid;
        CVPixelBufferRef picture = [output copyPixelBufferForItemTime:now itemTimeForDisplay:&shown];
        if (!picture) return NULL;
        own->pictures += 1;
        own->shown = frame_at(CMTIME_IS_NUMERIC(shown) ? shown : now, own->rate);
        *frame = own->shown;
        return picture;
    }
}

void media_player_counts(MediaPlayer *own, int64_t *pictures, int64_t *seeks) {
    *pictures = own->pictures;
    *seeks = own->seeks;
}

// ---- titles ----

uint8_t *media_letters(const char *text, double size, int64_t *width, int64_t *height) {
    @autoreleasepool {
        NSShadow *shadow = [NSShadow new];
        shadow.shadowColor = [NSColor colorWithWhite:0 alpha:0.6];
        shadow.shadowBlurRadius = size / 10;
        shadow.shadowOffset = NSMakeSize(0, -size / 40);
        NSDictionary *look = @{ NSFontAttributeName : [NSFont systemFontOfSize:size weight:NSFontWeightBold], NSForegroundColorAttributeName : NSColor.whiteColor,
                                NSShadowAttributeName : shadow };
        NSAttributedString *letters = [[NSAttributedString alloc] initWithString:@(text) attributes:look];
        NSSize needs = letters.size;
        double edge = ceil(size / 5);
        *width = (int64_t)ceil(needs.width + edge * 2);
        *height = (int64_t)ceil(needs.height + edge * 2);
        uint8_t *points = calloc((size_t)(*width * *height), 4);
        CGColorSpaceRef colors = CGColorSpaceCreateWithName(kCGColorSpaceSRGB);
        CGContextRef into = CGBitmapContextCreate(points, (size_t)*width, (size_t)*height, 8, (size_t)*width * 4, colors,
                                                  (uint32_t)kCGImageAlphaPremultipliedFirst | (uint32_t)kCGBitmapByteOrder32Little);
        CGColorSpaceRelease(colors);
        NSGraphicsContext *before = NSGraphicsContext.currentContext;
        NSGraphicsContext.currentContext = [NSGraphicsContext graphicsContextWithCGContext:into flipped:NO];
        [letters drawAtPoint:NSMakePoint(edge, edge)];
        NSGraphicsContext.currentContext = before;
        CGContextRelease(into);
        return points;
    }
}

// A writer that fails asks for nothing more, so nobody would ever say that both are done.
static bool written(dispatch_group_t both, AVAssetWriter *writer) {
    while (dispatch_group_wait(both, dispatch_time(DISPATCH_TIME_NOW, 200 * NSEC_PER_MSEC))) {
        if (writer.status == AVAssetWriterStatusWriting) continue;
        // A group that somebody still wants to leave must not go away.
        (void)CFBridgingRetain(both);
        return false;
    }
    return true;
}

// ---- export ----

// Blends the title into a frame, as the graphics processor does it for the preview: title + frame * (1 - opacity).
static void blend(CVPixelBufferRef frame, const MediaTitle *title) {
    CVPixelBufferLockBaseAddress(frame, 0);
    uint8_t *to = CVPixelBufferGetBaseAddress(frame);
    int64_t row = (int64_t)CVPixelBufferGetBytesPerRow(frame), width = (int64_t)CVPixelBufferGetWidth(frame), height = (int64_t)CVPixelBufferGetHeight(frame);
    int64_t left = llround(title->x), top = llround(title->y);
    for (int64_t y = MAX(0, -top); y < title->height && y + top < height; y++) {
        for (int64_t x = MAX(0, -left); x < title->width && x + left < width; x++) {
            const uint8_t *from = title->points + (y * title->width + x) * 4;
            if (from[3] == 0) continue;
            uint8_t *point = to + (y + top) * row + (x + left) * 4;
            for (int i = 0; i < 3; i++) point[i] = (uint8_t)MIN(255, from[i] + (point[i] * (255 - from[3]) + 127) / 255);
        }
    }
    CVPixelBufferUnlockBaseAddress(frame, 0);
}

int32_t media_export(const MediaPiece *pieces, int64_t count, const MediaTitle *title, MediaRate rate, int32_t width, int32_t height,
                     const char *path, _Atomic(double) *progress, char *error, int64_t room) {
    @autoreleasepool {
        NSError *why = nil;
        AVMutableComposition *all = compose(pieces, count, rate, &why);
        if (!all) return fail(error, room, @"cannot put the clips together", why);
        int64_t frames = 0;
        for (int64_t i = 0; i < count; i++) frames += pieces[i].length;
        if (frames == 0) return fail(error, room, @"there is nothing to export", nil);

#pragma clang diagnostic push
#pragma clang diagnostic ignored "-Wdeprecated-declarations"
        AVAssetTrack *video = [all tracksWithMediaType:AVMediaTypeVideo].firstObject;
        AVAssetTrack *sound = [all tracksWithMediaType:AVMediaTypeAudio].firstObject;
#pragma clang diagnostic pop

        AVAssetReader *reader = [AVAssetReader assetReaderWithAsset:all error:&why];
        if (!reader) return fail(error, room, @"cannot read the clips", why);
        AVAssetReaderVideoCompositionOutput *pictures = [AVAssetReaderVideoCompositionOutput assetReaderVideoCompositionOutputWithVideoTracks:@[ video ] videoSettings:surface_of(0, 0)];
        pictures.videoComposition = lay_out(all, pieces, count, rate, width, height);
        [reader addOutput:pictures];
        AVAssetReaderTrackOutput *samples = nil;
        if (sound.segments.count > 0) {
            samples = [AVAssetReaderTrackOutput assetReaderTrackOutputWithTrack:sound outputSettings:plain_sound()];
            [reader addOutput:samples];
        }

        NSURL *url = [NSURL fileURLWithPath:@(path)];
        [NSFileManager.defaultManager removeItemAtURL:url error:nil];
        AVAssetWriter *writer = [AVAssetWriter assetWriterWithURL:url fileType:AVFileTypeMPEG4 error:&why];
        if (!writer) return fail(error, room, @"cannot write the video", why);
        AVAssetWriterInput *to_video = [AVAssetWriterInput assetWriterInputWithMediaType:AVMediaTypeVideo outputSettings:@{
            AVVideoCodecKey : AVVideoCodecTypeH264, AVVideoWidthKey : @(width), AVVideoHeightKey : @(height),
            AVVideoCompressionPropertiesKey : @{ AVVideoAverageBitRateKey : @((int64_t)width * height * 6), AVVideoExpectedSourceFrameRateKey : @(rate.number / rate.of) },
        }];
        to_video.mediaTimeScale = (int32_t)rate.number;
        AVAssetWriterInputPixelBufferAdaptor *adaptor = [AVAssetWriterInputPixelBufferAdaptor assetWriterInputPixelBufferAdaptorWithAssetWriterInput:to_video
                                                                                                                    sourcePixelBufferAttributes:surface_of(width, height)];
        [writer addInput:to_video];
        AVAssetWriterInput *to_sound = nil;
        if (samples) {
            to_sound = [AVAssetWriterInput assetWriterInputWithMediaType:AVMediaTypeAudio outputSettings:@{
                AVFormatIDKey : @(kAudioFormatMPEG4AAC), AVSampleRateKey : @48000, AVNumberOfChannelsKey : @1, AVEncoderBitRateKey : @96000 }];
            [writer addInput:to_sound];
        }
        if (![reader startReading]) return fail(error, room, @"cannot read the clips", reader.error);
        if (![writer startWriting]) return fail(error, room, @"cannot write the video", writer.error);
        [writer startSessionAtSourceTime:kCMTimeZero];

        dispatch_group_t both = dispatch_group_create();
        __block int64_t frame = 0;
        dispatch_group_enter(both);
        [to_video requestMediaDataWhenReadyOnQueue:dispatch_queue_create("video", NULL) usingBlock:^{
            while (to_video.readyForMoreMediaData) {
                @autoreleasepool {
                    CMSampleBufferRef sample = frame < frames ? [pictures copyNextSampleBuffer] : NULL;
                    if (!sample) { [to_video markAsFinished]; dispatch_group_leave(both); return; }
                    CVPixelBufferRef picture = CMSampleBufferGetImageBuffer(sample);
                    if (title && title->points && frame >= title->from && frame < title->from + title->length) blend(picture, title);
                    BOOL written = [adaptor appendPixelBuffer:picture withPresentationTime:at(frame, rate)];
                    CFRelease(sample);
                    frame += 1;
                    if (progress) atomic_store(progress, (double)frame / (double)frames);
                    if (frame % 16 == 0) tell();
                    if (!written) { [to_video markAsFinished]; dispatch_group_leave(both); return; }
                }
            }
        }];
        if (samples) {
            dispatch_group_enter(both);
            [to_sound requestMediaDataWhenReadyOnQueue:dispatch_queue_create("sound", NULL) usingBlock:^{
                while (to_sound.readyForMoreMediaData) {
                    CMSampleBufferRef sample = [samples copyNextSampleBuffer];
                    BOOL written = sample && [to_sound appendSampleBuffer:sample];
                    if (sample) CFRelease(sample);
                    if (!written) { [to_sound markAsFinished]; dispatch_group_leave(both); return; }
                }
            }];
        }
        if (!written(both, writer)) return fail(error, room, @"cannot write the video", writer.error);
        if (reader.status == AVAssetReaderStatusFailed) { [writer cancelWriting]; return fail(error, room, @"cannot read the clips", reader.error); }
        dispatch_semaphore_t done = dispatch_semaphore_create(0);
        [writer endSessionAtSourceTime:at(frames, rate)];
        [writer finishWritingWithCompletionHandler:^{ dispatch_semaphore_signal(done); }];
        dispatch_semaphore_wait(done, DISPATCH_TIME_FOREVER);
        tell();
        if (writer.status != AVAssetWriterStatusCompleted) return fail(error, room, @"cannot write the video", writer.error);
        if (frame != frames) return fail(error, room, [NSString stringWithFormat:@"only %lld of %lld frames were written", frame, frames], nil);
        return 0;
    }
}

struct MediaExport {
    MediaPiece *pieces;
    MediaTitle title;
    char *path;
    _Atomic(double) progress;
    atomic_int state;
    char error[300];
};

MediaExport *media_export_start(const MediaPiece *pieces, int64_t count, const MediaTitle *title, MediaRate rate, int32_t width, int32_t height, const char *path) {
    MediaExport *own = calloc(1, sizeof(MediaExport));
    // Whoever asked goes on editing, so everything is copied, and the files stay open.
    own->pieces = malloc((size_t)count * sizeof(MediaPiece) + 1);
    memcpy(own->pieces, pieces, (size_t)count * sizeof(MediaPiece));
    for (int64_t i = 0; i < count; i++) if (pieces[i].media) atomic_fetch_add(&pieces[i].media->users, 1);
    if (title && title->points && title->length > 0) {
        size_t size = (size_t)(title->width * title->height) * 4;
        own->title = *title;
        own->title.points = memcpy(malloc(size), title->points, size);
    }
    own->path = strdup(path);
    dispatch_async(dispatch_get_global_queue(QOS_CLASS_USER_INITIATED, 0), ^{
        int32_t failed = media_export(own->pieces, count, &own->title, rate, width, height, own->path, &own->progress, own->error, sizeof(own->error));
        for (int64_t i = 0; i < count; i++) if (own->pieces[i].media) let_go(own->pieces[i].media);
        atomic_store(&own->state, failed ? 2 : 1);
        tell();
    });
    return own;
}

int32_t media_export_state(MediaExport *own, double *progress, char *error, int64_t room) {
    int32_t state = atomic_load(&own->state);
    *progress = atomic_load(&own->progress);
    if (state == 0) return 0;
    if (state == 2) snprintf(error, (size_t)room, "%s", own->error);
    free(own->pieces);
    free((void *)own->title.points);
    free(own->path);
    free(own);
    return state;
}

// ---- clips for tests ----

enum { FIELD = 24 };

int32_t media_make(const char *path, int64_t frames, MediaRate rate, int32_t width, int32_t height, uint32_t color, double tone, char *error, int64_t room) {
    @autoreleasepool {
        NSError *why = nil;
        NSURL *url = [NSURL fileURLWithPath:@(path)];
        [NSFileManager.defaultManager removeItemAtURL:url error:nil];
        AVAssetWriter *writer = [AVAssetWriter assetWriterWithURL:url fileType:AVFileTypeMPEG4 error:&why];
        if (!writer) return fail(error, room, @"cannot write the clip", why);
        AVAssetWriterInput *video = [AVAssetWriterInput assetWriterInputWithMediaType:AVMediaTypeVideo outputSettings:@{
            AVVideoCodecKey : AVVideoCodecTypeH264, AVVideoWidthKey : @(width), AVVideoHeightKey : @(height) }];
        video.mediaTimeScale = (int32_t)rate.number;
        AVAssetWriterInput *sound = [AVAssetWriterInput assetWriterInputWithMediaType:AVMediaTypeAudio outputSettings:@{
            AVFormatIDKey : @(kAudioFormatMPEG4AAC), AVSampleRateKey : @48000, AVNumberOfChannelsKey : @1, AVEncoderBitRateKey : @96000 }];
        AVAssetWriterInputPixelBufferAdaptor *adaptor = [AVAssetWriterInputPixelBufferAdaptor assetWriterInputPixelBufferAdaptorWithAssetWriterInput:video
                                                                                                                    sourcePixelBufferAttributes:surface_of(width, height)];
        [writer addInput:video];
        [writer addInput:sound];
        if (![writer startWriting]) return fail(error, room, @"cannot write the clip", writer.error);
        [writer startSessionAtSourceTime:kCMTimeZero];
        dispatch_group_t both = dispatch_group_create();
        dispatch_group_enter(both);
        __block int64_t frame = 0;
        [video requestMediaDataWhenReadyOnQueue:dispatch_queue_create("video", NULL) usingBlock:^{
            while (video.readyForMoreMediaData) {
                @autoreleasepool {
                    if (frame == frames) { [video markAsFinished]; dispatch_group_leave(both); return; }
                    CVPixelBufferRef picture = NULL;
                    if (adaptor.pixelBufferPool) CVPixelBufferPoolCreatePixelBuffer(NULL, adaptor.pixelBufferPool, &picture);
                    if (!picture) return;
                    CVPixelBufferLockBaseAddress(picture, 0);
                    uint8_t *points = CVPixelBufferGetBaseAddress(picture);
                    size_t row = CVPixelBufferGetBytesPerRow(picture);
                    memset_pattern4(points, &color, row * (size_t)height);
                    // Something that moves, to see how smooth it is.
                    int64_t place = frame * 8 % width;
                    for (int32_t y = height / 2; y < height / 2 + height / 8; y++)
                        for (int64_t x = place; x < MIN(place + width / 12, width); x++) *(uint32_t *)(points + (size_t)y * row + (size_t)x * 4) = 0xffffffff;
                    for (int32_t y = 0; y < FIELD; y++)
                        for (int32_t x = 0; x < FIELD * 16; x++) *(uint32_t *)(points + (size_t)y * row + (size_t)x * 4) = frame >> (x / FIELD) & 1 ? 0xffffffff : 0xff000000;
                    CVPixelBufferUnlockBaseAddress(picture, 0);
                    [adaptor appendPixelBuffer:picture withPresentationTime:at(frame, rate)];
                    CVPixelBufferRelease(picture);
                    frame += 1;
                }
            }
        }];
        dispatch_group_enter(both);
        const int64_t samples = frames * rate.of * 48000 / rate.number;
        __block int64_t sample = 0;
        AudioStreamBasicDescription kind = { .mSampleRate = 48000, .mFormatID = kAudioFormatLinearPCM, .mFormatFlags = kAudioFormatFlagIsFloat | kAudioFormatFlagIsPacked,
                                             .mBytesPerPacket = 4, .mFramesPerPacket = 1, .mBytesPerFrame = 4, .mChannelsPerFrame = 1, .mBitsPerChannel = 32 };
        CMAudioFormatDescriptionRef described = NULL;
        CMAudioFormatDescriptionCreate(NULL, &kind, 0, NULL, 0, NULL, NULL, &described);
        [sound requestMediaDataWhenReadyOnQueue:dispatch_queue_create("sound", NULL) usingBlock:^{
            while (sound.readyForMoreMediaData) {
                int64_t count = MIN(4800, samples - sample);
                if (count <= 0) { [sound markAsFinished]; dispatch_group_leave(both); return; }
                CMBlockBufferRef block = NULL;
                CMBlockBufferCreateWithMemoryBlock(NULL, NULL, (size_t)count * 4, NULL, NULL, 0, (size_t)count * 4, kCMBlockBufferAssureMemoryNowFlag, &block);
                char *bytes = NULL;
                CMBlockBufferGetDataPointer(block, 0, NULL, NULL, &bytes);
                // A tenth of a second of sound at the start of each second.
                for (int64_t i = 0; i < count; i++)
                    ((float *)bytes)[i] = (sample + i) % 48000 < 4800 ? 0.5f * (float)sin((double)(sample + i) * tone * 2 * M_PI / 48000) : 0;
                CMSampleBufferRef part = NULL;
                CMAudioSampleBufferCreateReadyWithPacketDescriptions(NULL, block, described, count, CMTimeMake(sample, 48000), NULL, &part);
                [sound appendSampleBuffer:part];
                CFRelease(part);
                CFRelease(block);
                sample += count;
            }
        }];
        if (!written(both, writer)) return fail(error, room, @"cannot write the clip", writer.error);
        CFRelease(described);
        dispatch_semaphore_t done = dispatch_semaphore_create(0);
        [writer finishWritingWithCompletionHandler:^{ dispatch_semaphore_signal(done); }];
        dispatch_semaphore_wait(done, DISPATCH_TIME_FOREVER);
        return writer.status == AVAssetWriterStatusCompleted ? 0 : fail(error, room, @"cannot write the clip", writer.error);
    }
}

int64_t media_number(void *pixel_buffer) {
    CVPixelBufferRef picture = pixel_buffer;
    CVPixelBufferLockBaseAddress(picture, kCVPixelBufferLock_ReadOnly);
    bool planes = CVPixelBufferIsPlanar(picture);
    const uint8_t *points = planes ? CVPixelBufferGetBaseAddressOfPlane(picture, 0) : CVPixelBufferGetBaseAddress(picture);
    size_t row = planes ? CVPixelBufferGetBytesPerRowOfPlane(picture, 0) : CVPixelBufferGetBytesPerRow(picture), each = planes ? 1 : 4;
    int64_t number = 0;
    for (int64_t i = 0; i < 16; i++) if (points[FIELD / 2 * row + (size_t)(i * FIELD + FIELD / 2) * each + (planes ? 0 : 1)] > 127) number |= (int64_t)1 << i;
    CVPixelBufferUnlockBaseAddress(picture, kCVPixelBufferLock_ReadOnly);
    return number;
}
