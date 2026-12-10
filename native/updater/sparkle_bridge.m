#import <AppKit/AppKit.h>
#import <Sparkle/Sparkle.h>

static SPUStandardUpdaterController *afs_updater_controller;

static BOOL AFSStringEquals(id value, const char *expected) {
    if (![value isKindOfClass:[NSString class]] || expected == NULL) {
        return NO;
    }
    return [(NSString *)value isEqualToString:[NSString stringWithUTF8String:expected]];
}

// This bridge deliberately exposes no install/download action. Sparkle's own
// standard user driver presents its signed-update prompt and requires a click.
int32_t afs_sparkle_start(const char *expected_feed, const char *expected_key) {
    if (![NSThread isMainThread] || expected_feed == NULL || expected_key == NULL) {
        return 0;
    }

    NSDictionary *info = NSBundle.mainBundle.infoDictionary;
    if (!AFSStringEquals(info[@"SUFeedURL"], expected_feed) ||
        !AFSStringEquals(info[@"SUPublicEDKey"], expected_key) ||
        ![info[@"SUEnableAutomaticChecks"] boolValue] ||
        [info[@"SUAutomaticallyUpdate"] boolValue] ||
        [info[@"SUAllowsAutomaticUpdates"] boolValue]) {
        return 0;
    }

    if (afs_updater_controller == nil) {
        SPUStandardUpdaterController *controller = [[SPUStandardUpdaterController alloc]
            initWithStartingUpdater:NO updaterDelegate:nil userDriverDelegate:nil];
        // The developer policy is stricter than user defaults: even a stale
        // or manually edited preference cannot enable background downloads.
        controller.updater.automaticallyDownloadsUpdates = NO;
        if (controller.updater.automaticallyDownloadsUpdates ||
            controller.updater.allowsAutomaticUpdates) {
            return 0;
        }
        NSError *error = nil;
        if (![controller.updater startUpdater:&error]) {
            return 0;
        }
        controller.updater.automaticallyDownloadsUpdates = NO;
        afs_updater_controller = controller;
    }

    // Sparkle documents this immediate launch check only when automatic
    // checks are enabled. A user's persisted opt-out is respected.
    if (afs_updater_controller.updater.automaticallyChecksForUpdates) {
        [afs_updater_controller.updater checkForUpdatesInBackground];
    }
    return 1;
}
