// Schedules a calendar reminder with the system notification center so it can
// appear after LettAi has quit. The running app cancels these on the next
// launch and announces anything still ahead itself.

#import <Foundation/Foundation.h>

static NSString *const LettAiSchedulePrefix = @"lettai-cal-";

static NSString *LettAiCString(const char *value) {
    if (value == NULL) {
        return @"";
    }
    NSString *text = [NSString stringWithUTF8String:value];
    return text == nil ? @"" : text;
}

BOOL lettai_schedule_user_notification(const char *identifier, const char *title, const char *body, double delivery_unix, BOOL play_sound) {
    @autoreleasepool {
        NSString *ident = LettAiCString(identifier);
        NSTimeInterval now = [NSDate date].timeIntervalSince1970;
        if (ident.length == 0 || delivery_unix <= now) {
            return NO;
        }
        NSUserNotificationCenter *center = [NSUserNotificationCenter defaultUserNotificationCenter];
        NSMutableArray<NSUserNotification *> *stale = [NSMutableArray array];
        for (NSUserNotification *existing in center.scheduledNotifications) {
            if ([existing.identifier isEqualToString:ident]) {
                [stale addObject:existing];
            }
        }
        for (NSUserNotification *existing in stale) {
            [center removeScheduledNotification:existing];
        }
        NSUserNotification *note = [[NSUserNotification alloc] init];
        note.identifier = ident;
        note.title = LettAiCString(title);
        note.informativeText = LettAiCString(body);
        note.deliveryDate = [NSDate dateWithTimeIntervalSince1970:delivery_unix];
        if (play_sound) {
            note.soundName = NSUserNotificationDefaultSoundName;
        }
        [center scheduleNotification:note];
        return YES;
    }
}

void lettai_cancel_scheduled_calendar_notifications(void) {
    @autoreleasepool {
        NSUserNotificationCenter *center = [NSUserNotificationCenter defaultUserNotificationCenter];
        NSMutableArray<NSUserNotification *> *mine = [NSMutableArray array];
        for (NSUserNotification *note in center.scheduledNotifications) {
            if ([note.identifier hasPrefix:LettAiSchedulePrefix]) {
                [mine addObject:note];
            }
        }
        for (NSUserNotification *note in mine) {
            [center removeScheduledNotification:note];
        }
    }
}
