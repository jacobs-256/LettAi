// Plays one of LettAi's own notification sounds. A CoreAudio stream opened
// off the main thread stays silent here, so the samples go out as a WAV
// through NSSound on the main run loop.

#import <AppKit/AppKit.h>
#import <Foundation/Foundation.h>

@interface LettaiSoundKeeper : NSObject <NSSoundDelegate>
@end

@implementation LettaiSoundKeeper {
    NSMutableArray<NSSound *> *playing;
    NSSound *alarm;
}

- (instancetype)init {
    self = [super init];
    if (self) {
        playing = [NSMutableArray array];
    }
    return self;
}

- (void)playWav:(NSData *)data {
    NSSound *sound = [[NSSound alloc] initWithData:data];
    if (sound == nil) {
        return;
    }
    sound.delegate = self;
    [playing addObject:sound];
    [sound play];
}

- (void)playAlarm:(NSData *)data {
    [alarm stop];
    alarm = [[NSSound alloc] initWithData:data];
    if (alarm == nil) {
        return;
    }
    alarm.loops = YES;
    alarm.delegate = self;
    [alarm play];
}

- (void)stopAlarm {
    NSSound *current = alarm;
    alarm = nil;
    current.delegate = nil;
    [current stop];
}

- (void)sound:(NSSound *)sound didFinishPlaying:(BOOL)finished {
    (void)finished;
    if (sound == alarm) {
        // A looping alarm finishes only when it is stopped. Dropping it here
        // would cut the ring after one pass.
        if (!sound.loops) {
            alarm = nil;
        }
        return;
    }
    [playing removeObject:sound];
}

@end

static LettaiSoundKeeper *lettaiSoundKeeper;

BOOL lettai_play_wav(const uint8_t *bytes, size_t length) {
    if (bytes == NULL || length == 0) {
        return NO;
    }
    NSData *data = [NSData dataWithBytes:bytes length:length];
    if (data == nil) {
        return NO;
    }
    dispatch_async(dispatch_get_main_queue(), ^{
        if (lettaiSoundKeeper == nil) {
            lettaiSoundKeeper = [LettaiSoundKeeper new];
        }
        [lettaiSoundKeeper playWav:data];
    });
    return YES;
}

BOOL lettai_play_alarm(const uint8_t *bytes, size_t length) {
    if (bytes == NULL || length == 0) {
        return NO;
    }
    NSData *data = [NSData dataWithBytes:bytes length:length];
    if (data == nil) {
        return NO;
    }
    dispatch_async(dispatch_get_main_queue(), ^{
        if (lettaiSoundKeeper == nil) {
            lettaiSoundKeeper = [LettaiSoundKeeper new];
        }
        [lettaiSoundKeeper playAlarm:data];
    });
    return YES;
}

void lettai_stop_alarm(void) {
    dispatch_async(dispatch_get_main_queue(), ^{
        [lettaiSoundKeeper stopAlarm];
    });
}
