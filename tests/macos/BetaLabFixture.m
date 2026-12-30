// Owned, non-focus-stealing synthetic AppKit qualification fixture for
// automated macOS AX / AXObserver / NativeReaderRuntime verification.
// Never activates or steals foreground focus from the user; no personal data.
#import <AppKit/AppKit.h>

@interface AABetaFixture : NSObject <NSApplicationDelegate>
@property(nonatomic, strong) NSWindow *window;
@property(nonatomic, copy) NSString *mode;
@property(nonatomic, strong) NSButton *actionButton;
@end

@implementation AABetaFixture
- (void)onSyntheticAction:(id)sender {
    (void)sender;
    self.actionButton.title = @"Synthetic Action Activated";
    NSString *actPath = NSProcessInfo.processInfo.environment[@"ALLALOUD_MAC_ACTION_FILE"];
    if (actPath.length > 0) {
        [@"activated\n" writeToFile:actPath atomically:YES encoding:NSUTF8StringEncoding error:nil];
    }
}
- (void)applicationDidFinishLaunching:(NSNotification *)notification {
    (void)notification;
    BOOL isBoard = [self.mode isEqualToString:@"b"];
    self.window = [[NSWindow alloc]
        initWithContentRect:NSMakeRect(40, 40, 620, 420)
                  styleMask:NSWindowStyleMaskTitled | NSWindowStyleMaskClosable
                    backing:NSBackingStoreBuffered
                      defer:NO];
    self.window.title = isBoard
        ? @"AllAloud Synthetic Chess Fixture"
        : @"AllAloud Synthetic Beta Fixture A";
    NSView *view = self.window.contentView;

    NSTextView *text = [[NSTextView alloc] initWithFrame:NSMakeRect(20, 290, 580, 100)];
    text.string = isBoard
        ? @"e2 White Pawn. 1. e4 e5."
        : @"Hello world. שלום עולם. Привет мир! A😀e\u0301";
    text.editable = NO;
    text.selectable = YES;
    text.accessibilityLabel = isBoard ? @"Synthetic Chess Board Text" : @"Synthetic Multilingual Text";
    [view addSubview:text];

    NSSecureTextField *secure = [[NSSecureTextField alloc] initWithFrame:NSMakeRect(20, 248, 320, 28)];
    secure.stringValue = @"synthetic-fixture-secret";
    secure.accessibilityLabel = @"Synthetic Protected Field";
    [view addSubview:secure];

    NSComboBox *combo = [[NSComboBox alloc] initWithFrame:NSMakeRect(360, 248, 220, 28)];
    combo.accessibilityLabel = @"Synthetic Combo";
    [combo addItemsWithObjectValues:@[@"Alpha", @"Beta", @"Gamma"]];
    [combo selectItemAtIndex:0];
    [view addSubview:combo];

    NSSearchField *search = [[NSSearchField alloc] initWithFrame:NSMakeRect(20, 206, 260, 26)];
    search.accessibilityLabel = @"Synthetic Search";
    search.stringValue = @"report";
    [view addSubview:search];

    NSTabView *tabs = [[NSTabView alloc] initWithFrame:NSMakeRect(300, 160, 280, 74)];
    NSTabViewItem *tab1 = [[NSTabViewItem alloc] initWithIdentifier:@"general"];
    tab1.label = @"General Tab";
    NSTabViewItem *tab2 = [[NSTabViewItem alloc] initWithIdentifier:@"details"];
    tab2.label = @"Details Tab";
    [tabs addTabViewItem:tab1];
    [tabs addTabViewItem:tab2];
    [view addSubview:tabs];

    NSButton *check = [NSButton checkboxWithTitle:@"Synthetic Option" target:nil action:nil];
    check.frame = NSMakeRect(20, 160, 220, 24);
    check.state = NSControlStateValueOn;
    [view addSubview:check];

    NSButton *mixed = [NSButton checkboxWithTitle:@"Synthetic Mixed Check" target:nil action:nil];
    mixed.frame = NSMakeRect(20, 128, 240, 24);
    mixed.allowsMixedState = YES;
    mixed.state = NSControlStateValueMixed;
    [view addSubview:mixed];

    NSButton *radioA = [NSButton radioButtonWithTitle:@"Synthetic Radio A" target:nil action:nil];
    radioA.frame = NSMakeRect(20, 96, 180, 24);
    radioA.state = NSControlStateValueOn;
    [view addSubview:radioA];

    NSButton *disabledBtn = [NSButton buttonWithTitle:@"Synthetic Disabled" target:nil action:nil];
    disabledBtn.frame = NSMakeRect(220, 92, 180, 30);
    disabledBtn.enabled = NO;
    [view addSubview:disabledBtn];

    NSButton *btn = [NSButton buttonWithTitle:@"Synthetic Action" target:self action:@selector(onSyntheticAction:)];
    btn.frame = NSMakeRect(20, 32, 180, 30);
    self.actionButton = btn;
    [view addSubview:btn];

    [self.window makeFirstResponder:text];
    [text setSelectedRange:NSMakeRange(0, 0)];
    // Order behind existing windows without activating or stealing user focus.
    [self.window orderBack:nil];

    // Write readiness marker if requested via env var.
    NSString *readyPath = NSProcessInfo.processInfo.environment[@"ALLALOUD_MAC_READY_FILE"];
    if (readyPath.length > 0) {
        [@"ready\n" writeToFile:readyPath atomically:YES encoding:NSUTF8StringEncoding error:nil];
    }
}

- (BOOL)applicationShouldTerminateAfterLastWindowClosed:(NSApplication *)sender {
    (void)sender;
    return YES;
}
@end

int main(int argc, const char *argv[]) {
    @autoreleasepool {
        NSString *mode = @"a";
        for (int i = 1; i + 1 < argc; i++) {
            if (strcmp(argv[i], "--mode") == 0) {
                mode = [NSString stringWithUTF8String:argv[i + 1]] ?: @"a";
            }
        }
        NSApplication *app = NSApplication.sharedApplication;
        AABetaFixture *delegate = [AABetaFixture new];
        delegate.mode = mode;
        app.delegate = delegate;
        // Accessory policy guarantees zero Dock bounce and zero foreground focus steal.
        [app setActivationPolicy:NSApplicationActivationPolicyAccessory];
        [app run];
    }
    return 0;
}
