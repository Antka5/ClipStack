// Gives a Mac without a sharp screen, such as a GitHub runner, a made-up one like that
// of a MacBook, and makes it the main one while a command runs.
//
//   clang -fobjc-arc -framework AppKit scripts/retina-screen.m -o retina-screen
//   ./retina-screen ./scripts/make-demo.sh
//
// These classes are in macOS but not in its headers: only for tests, never in the app.

#import <AppKit/AppKit.h>

@interface CGVirtualDisplayDescriptor : NSObject
@property(strong) dispatch_queue_t queue;
@property(strong) NSString *name;
@property unsigned int maxPixelsWide, maxPixelsHigh, productID, vendorID, serialNum;
@property CGSize sizeInMillimeters;
@end

@interface CGVirtualDisplayMode : NSObject
- (instancetype)initWithWidth:(unsigned int)width height:(unsigned int)height refreshRate:(double)rate;
@end

@interface CGVirtualDisplaySettings : NSObject
@property unsigned int hiDPI;
@property(strong) NSArray<CGVirtualDisplayMode *> *modes;
@end

@interface CGVirtualDisplay : NSObject
@property(readonly) CGDirectDisplayID displayID;
- (instancetype)initWithDescriptor:(CGVirtualDisplayDescriptor *)descriptor;
- (BOOL)applySettings:(CGVirtualDisplaySettings *)settings;
@end

int main(int count, char *words[]) {
    if (count < 2) {
        puts("usage: retina-screen command [arguments]");
        return 1;
    }
    const unsigned int width = 1512, height = 982;
    CGDirectDisplayID old = CGMainDisplayID();
    CGVirtualDisplayDescriptor *d = [NSClassFromString(@"CGVirtualDisplayDescriptor") new];
    d.queue = dispatch_get_main_queue();
    d.name = @"Retina";
    d.maxPixelsWide = width * 2;
    d.maxPixelsHigh = height * 2;
    d.sizeInMillimeters = CGSizeMake(302, 196);
    d.productID = d.vendorID = d.serialNum = 1;
    CGVirtualDisplay *screen = [[NSClassFromString(@"CGVirtualDisplay") alloc] initWithDescriptor:d];
    CGVirtualDisplaySettings *s = [NSClassFromString(@"CGVirtualDisplaySettings") new];
    s.hiDPI = 1;
    s.modes = @[ [[NSClassFromString(@"CGVirtualDisplayMode") alloc] initWithWidth:width height:height refreshRate:60] ];
    if (!screen || ![screen applySettings:s]) {
        puts("no virtual screen");
        return 1;
    }
    sleep(2);
    CGDisplayConfigRef change;
    CGBeginDisplayConfiguration(&change);
    CGConfigureDisplayOrigin(change, screen.displayID, 0, 0);
    CGConfigureDisplayOrigin(change, old, width, 0);
    CGError e = CGCompleteDisplayConfiguration(change, kCGConfigureForSession);
    sleep(2);
    CGDisplayModeRef mode = CGDisplayCopyDisplayMode(screen.displayID);
    if (e || CGMainDisplayID() != screen.displayID || CGDisplayModeGetPixelWidth(mode) != width * 2) {
        puts("the made-up screen is not the main one, or not sharp");
        return 1;
    }
    NSMutableArray *arguments = [NSMutableArray array];
    for (int i = 1; i < count; i++) [arguments addObject:@(words[i])];
    NSTask *command = [NSTask new];
    command.executableURL = [NSURL fileURLWithPath:@"/usr/bin/env"];
    command.arguments = arguments;
    command.terminationHandler = ^(NSTask *done) { exit(done.terminationStatus); };
    if (![command launchAndReturnError:nil]) return 1;
    dispatch_main();
}
