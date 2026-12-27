// Original, narrowly scoped synthetic fixture for the convergence checkpoint.
// No desktop observation, key injection, or personal content.
#import <AppKit/AppKit.h>

@interface AAValidation : NSObject <NSApplicationDelegate>
@property(nonatomic,strong) NSWindow *window;
@end
@implementation AAValidation
- (void)applicationDidFinishLaunching:(NSNotification *)notification {
    (void)notification;
    self.window = [[NSWindow alloc] initWithContentRect:NSMakeRect(0, 0, 550, 220)
        styleMask:NSWindowStyleMaskTitled|NSWindowStyleMaskClosable
        backing:NSBackingStoreBuffered defer:NO];
    self.window.title = @"AllAloud synthetic validation";
    NSView *view = self.window.contentView;
    NSTextView *text = [[NSTextView alloc] initWithFrame:NSMakeRect(20,100,510,100)];
    text.string = @"Alpha beta.\nA😀e\u0301 אב";
    text.editable = NO;
    text.selectable = YES;
    text.accessibilityLabel = @"Synthetic text document";
    text.accessibilityIdentifier = @"allaloud.fixture.text";
    [view addSubview:text];
    NSSecureTextField *secure = [[NSSecureTextField alloc] initWithFrame:NSMakeRect(20,40,510,30)];
    secure.stringValue = @"not-a-real-password";
    secure.accessibilityLabel = @"Synthetic protected field";
    secure.accessibilityIdentifier = @"allaloud.fixture.secure";
    [view addSubview:secure];
    text.nextKeyView = secure;
    secure.nextKeyView = text;
    [self.window center];
    [self.window makeKeyAndOrderFront:nil];
    [self.window makeFirstResponder:text];
    [text setSelectedRange:NSMakeRange(6,0)];
}
- (BOOL)applicationShouldTerminateAfterLastWindowClosed:(NSApplication *)sender {
    (void)sender;
    return YES;
}
@end

int main(void) {
    @autoreleasepool {
        NSApplication *app = NSApplication.sharedApplication;
        AAValidation *delegate = [AAValidation new];
        app.delegate = delegate;
        [app setActivationPolicy:NSApplicationActivationPolicyRegular];
        [app run];
    }
    return 0;
}
