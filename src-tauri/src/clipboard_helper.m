#import <AppKit/AppKit.h>
#include <dispatch/dispatch.h>

bool copy_string_to_pasteboard(const char *str) {
    if (!str) return false;

    __block bool result = false;
    NSString *nsStr = [NSString stringWithUTF8String:str];

    // NSPasteboard is not documented as thread-safe; dispatch to main thread
    if ([NSThread isMainThread]) {
        NSPasteboard *pb = [NSPasteboard generalPasteboard];
        [pb clearContents];
        result = [pb setString:nsStr forType:NSPasteboardTypeString];
    } else {
        dispatch_sync(dispatch_get_main_queue(), ^{
            NSPasteboard *pb = [NSPasteboard generalPasteboard];
            [pb clearContents];
            result = [pb setString:nsStr forType:NSPasteboardTypeString];
        });
    }

    return result;
}

static void on_main(dispatch_block_t block) {
    if ([NSThread isMainThread]) block();
    else dispatch_sync(dispatch_get_main_queue(), block);
}

// Marked as concealed so clipboard managers that follow nspasteboard.org skip it,
// and as current-host-only so Universal Clipboard does not send it to other devices.
bool copy_string_to_pasteboard_private(const char *str) {
    if (!str) return false;
    NSString *text = [NSString stringWithUTF8String:str];
    __block bool result = false;
    on_main(^{
        NSPasteboard *pb = [NSPasteboard generalPasteboard];
        [pb prepareForNewContentsWithOptions:NSPasteboardContentsCurrentHostOnly];
        result = [pb setString:text forType:NSPasteboardTypeString];
        [pb setString:@"" forType:@"org.nspasteboard.ConcealedType"];
    });
    return result;
}

void clear_pasteboard_if_equal(const char *str) {
    if (!str) return;
    NSString *text = [NSString stringWithUTF8String:str];
    on_main(^{
        NSPasteboard *pb = [NSPasteboard generalPasteboard];
        if ([[pb stringForType:NSPasteboardTypeString] isEqualToString:text]) [pb clearContents];
    });
}
