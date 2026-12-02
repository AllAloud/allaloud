// Independently created synthetic AppKit validation fixture. No real user data.
#import <AppKit/AppKit.h>

@interface FixtureDelegate : NSObject <NSApplicationDelegate>
@property(nonatomic,strong) NSWindow *window;
@end
@implementation FixtureDelegate
- (void)applicationDidFinishLaunching:(NSNotification *)notification {
    (void)notification;
    self.window = [[NSWindow alloc] initWithContentRect:NSMakeRect(0,0,640,480)
        styleMask:NSWindowStyleMaskTitled|NSWindowStyleMaskClosable
        backing:NSBackingStoreBuffered defer:NO];
    self.window.title = @"AllAloud validation fixture";
    NSView *view = self.window.contentView;
    NSButton *button = [NSButton buttonWithTitle:@"Open sample" target:nil action:nil];
    button.frame = NSMakeRect(20,420,180,32); [view addSubview:button];
    NSButton *check = [NSButton checkboxWithTitle:@"Enable sample" target:nil action:nil];
    check.frame = NSMakeRect(20,380,230,32); [view addSubview:check];
    NSTextField *field = [[NSTextField alloc] initWithFrame:NSMakeRect(20,335,550,30)];
    field.stringValue = @"Fixture label"; field.accessibilityLabel = @"Sample field";
    [view addSubview:field];
    NSSecureTextField *secure = [[NSSecureTextField alloc] initWithFrame:NSMakeRect(20,295,550,30)];
    secure.accessibilityLabel = @"Synthetic password"; [view addSubview:secure];
    NSScrollView *scroll = [[NSScrollView alloc] initWithFrame:NSMakeRect(20,20,600,250)];
    scroll.hasVerticalScroller = YES; scroll.borderType = NSBezelBorder;
    NSTextView *text = [[NSTextView alloc] initWithFrame:scroll.contentView.bounds];
    text.string = @"Alpha beta.\nSecond line: A😀e\u0301.\nאבג שלום\n\nFinal paragraph.";
    text.accessibilityLabel = @"Synthetic text document";
    text.verticallyResizable = YES;
    scroll.documentView = text; [view addSubview:scroll];
    button.nextKeyView = check; check.nextKeyView = field; field.nextKeyView = secure;
    secure.nextKeyView = text; text.nextKeyView = button;
    [self.window center]; [self.window makeKeyAndOrderFront:nil];
    [self.window makeFirstResponder:button];
    [NSApp activateIgnoringOtherApps:YES];
}
- (BOOL)applicationShouldTerminateAfterLastWindowClosed:(NSApplication *)sender {
    (void)sender; return YES;
}
@end

int main(void) {
    @autoreleasepool {
        NSApplication *app = NSApplication.sharedApplication;
        [app setActivationPolicy:NSApplicationActivationPolicyRegular];
        FixtureDelegate *delegate = [[FixtureDelegate alloc] init];
        app.delegate = delegate;
        [app run];
    }
    return 0;
}
