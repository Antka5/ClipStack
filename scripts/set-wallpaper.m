// Puts a picture on the desktop of every screen. Only for a Mac nobody uses, such as a
// GitHub runner: the old picture is not put back.
//
//   clang -fobjc-arc -framework AppKit scripts/set-wallpaper.m -o set-wallpaper
//   ./set-wallpaper picture.png

#import <AppKit/AppKit.h>

int main(int count, char *words[]) {
    if (count != 2) {
        puts("usage: set-wallpaper picture");
        return 1;
    }
    NSURL *picture = [NSURL fileURLWithPath:@(words[1])];
    for (NSScreen *screen in NSScreen.screens) {
        NSError *error;
        if (![NSWorkspace.sharedWorkspace setDesktopImageURL:picture forScreen:screen options:@{} error:&error]) {
            NSLog(@"%@", error);
            return 1;
        }
    }
    return 0;
}
