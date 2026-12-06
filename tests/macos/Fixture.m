// Independently created synthetic AppKit validation fixture. No real user data.
#import <AppKit/AppKit.h>
#import <sys/resource.h>
#import <math.h>

@interface FixtureDelegate : NSObject <NSApplicationDelegate>
@property(nonatomic,strong) NSWindow *window;
@property(nonatomic,copy) NSString *effectFile;
@property(nonatomic,copy) NSString *lineFile;
@property(nonatomic,copy) NSString *creditLifecycleDirectory;
@property(nonatomic,strong) NSTimer *creditMeasurementTimer;
@property(nonatomic,copy) NSString *creditLayout;
@property(nonatomic) NSTimeInterval creditMeasurementStart;
@property(nonatomic) NSTimeInterval creditLastTick;
@property(nonatomic) NSTimeInterval creditMaxGap;
@property(nonatomic) NSUInteger creditTicks;
@property(nonatomic) NSUInteger creditLateTicks;
@property(nonatomic) double creditInitialCpu;
@end
@implementation FixtureDelegate
- (void)recordCheckboxAction:(NSButton *)sender {
    if (self.effectFile && sender.state == NSControlStateValueOn) {
        [@"checkbox-on" writeToFile:self.effectFile atomically:YES encoding:NSUTF8StringEncoding error:NULL];
    }
}
- (void)creditLifecycle:(NSString *)phase {
    if (!self.creditLifecycleDirectory) return;
    NSString *path = [self.creditLifecycleDirectory stringByAppendingPathComponent:phase];
    NSString *pid = [NSString stringWithFormat:@"%d", NSProcessInfo.processInfo.processIdentifier];
    [pid writeToFile:path atomically:YES encoding:NSUTF8StringEncoding error:NULL];
}
// Content-free provider telemetry: fixed-size counters on the existing
// AppKit main loop. No per-tick I/O or content access, and no reader-side
// scheduling or authority. A delayed timer is diagnostic, not a proof
// of the cause of a failed AX call.
- (void)beginCreditMeasurements:(NSString *)layout {
    if (!self.creditLifecycleDirectory) return;
    self.creditLayout = layout;
    self.creditMeasurementStart = NSProcessInfo.processInfo.systemUptime;
    self.creditLastTick = self.creditMeasurementStart;
    struct rusage usage = {0};
    if (getrusage(RUSAGE_SELF, &usage) == 0) {
        self.creditInitialCpu = usage.ru_utime.tv_sec + usage.ru_utime.tv_usec / 1e6
            + usage.ru_stime.tv_sec + usage.ru_stime.tv_usec / 1e6;
    }
    __weak FixtureDelegate *owner = self;
    self.creditMeasurementTimer = [NSTimer timerWithTimeInterval:0.05 repeats:YES block:^(NSTimer *timer) {
        (void)timer;
        FixtureDelegate *fixture = owner;
        if (!fixture) return;
        NSTimeInterval now = NSProcessInfo.processInfo.systemUptime;
        NSTimeInterval gap = now - fixture.creditLastTick;
        fixture.creditLastTick = now;
        fixture.creditMaxGap = fmax(fixture.creditMaxGap, gap);
        fixture.creditTicks += 1;
        if (gap > 0.15) fixture.creditLateTicks += 1;
    }];
    [[NSRunLoop mainRunLoop] addTimer:self.creditMeasurementTimer forMode:NSRunLoopCommonModes];
}
- (void)finishCreditMeasurements {
    if (!self.creditLayout || !self.creditLifecycleDirectory) return;
    [self.creditMeasurementTimer invalidate];
    NSTimeInterval now = NSProcessInfo.processInfo.systemUptime;
    NSTimeInterval finalGap = now - self.creditLastTick;
    self.creditMaxGap = fmax(self.creditMaxGap, finalGap);
    struct rusage usage = {0};
    BOOL available = getrusage(RUSAGE_SELF, &usage) == 0;
    double cpu = available ? (usage.ru_utime.tv_sec + usage.ru_utime.tv_usec / 1e6
        + usage.ru_stime.tv_sec + usage.ru_stime.tv_usec / 1e6 - self.creditInitialCpu) : 0;
    NSDictionary *record = @{
        @"event": @"doc_p01_provider_measurement",
        @"pid": @(NSProcessInfo.processInfo.processIdentifier),
        @"layout": self.creditLayout,
        @"elapsed_ms": @((now - self.creditMeasurementStart) * 1000.0),
        @"main_loop_ticks": @(self.creditTicks),
        @"late_intervals_over_150ms": @(self.creditLateTicks),
        @"max_main_loop_gap_ms": @(self.creditMaxGap * 1000.0),
        @"final_gap_ms": @(finalGap * 1000.0),
        @"rusage_available": @(available),
        @"cpu_ms": @(fmax(0, cpu) * 1000.0),
        @"peak_rss_bytes": @(available ? usage.ru_maxrss : 0),
    };
    NSData *data = [NSJSONSerialization dataWithJSONObject:record options:0 error:NULL];
    if (data) [data writeToFile:[self.creditLifecycleDirectory stringByAppendingPathComponent:@"provider-measurement.json"] atomically:YES];
}
- (void)applicationWillTerminate:(NSNotification *)notification {
    (void)notification;
    [self finishCreditMeasurements];
    [self creditLifecycle:@"terminating"];
}
- (void)applicationDidFinishLaunching:(NSNotification *)notification {
    (void)notification;
    self.window = [[NSWindow alloc] initWithContentRect:NSMakeRect(0,0,640,480)
        styleMask:NSWindowStyleMaskTitled|NSWindowStyleMaskClosable
        backing:NSBackingStoreBuffered defer:NO];
    self.window.title = @"AllAloud validation fixture";
    NSView *view = self.window.contentView;
    NSButton *button = [NSButton buttonWithTitle:@"Open sample" target:nil action:nil];
    button.frame = NSMakeRect(20,420,180,32); [view addSubview:button];
    NSButton *check = [NSButton checkboxWithTitle:@"Enable sample" target:self action:@selector(recordCheckboxAction:)];
    check.accessibilityIdentifier = @"allaloud.fixture.action-checkbox";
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
    text.horizontallyResizable = NO;
    text.textContainer.widthTracksTextView = YES;
    [text.textStorage appendAttributedString:[[NSAttributedString alloc] initWithString:
        @"\nA long synthetic paragraph for native visual wrapping. Words before the anchor provide enough content to fill a line. More synthetic words keep the paragraph wrapped in the narrow validation window. The wrap-anchor marker is in the middle of the paragraph, followed by additional words for a further visual line. Nothing here is personal."]];
    scroll.documentView = text; [view addSubview:scroll];
    button.nextKeyView = check; check.nextKeyView = field; field.nextKeyView = secure;
    secure.nextKeyView = text; text.nextKeyView = button;
    [self.window center]; [self.window makeKeyAndOrderFront:nil];
    [self.window makeFirstResponder:button];
    [NSApp activateIgnoringOtherApps:YES];
    NSArray<NSString *> *arguments = NSProcessInfo.processInfo.arguments;
    NSUInteger effectIndex = [arguments indexOfObject:@"--effect-file"];
    if (effectIndex != NSNotFound && effectIndex + 1 < arguments.count) {
        self.effectFile = arguments[effectIndex + 1];
    }
    NSUInteger lineIndex = [arguments indexOfObject:@"--line-file"];
    if (lineIndex != NSNotFound && lineIndex + 1 < arguments.count) {
        self.lineFile = arguments[lineIndex + 1];
    }
    NSUInteger lifecycleIndex = [arguments indexOfObject:@"--document-credit-fixture-directory"];
    if (lifecycleIndex != NSNotFound && lifecycleIndex + 1 < arguments.count) {
        self.creditLifecycleDirectory = arguments[lifecycleIndex + 1];
    }
    NSUInteger recoveryIndex = [arguments indexOfObject:@"--recovery-exit-file"];
    if (recoveryIndex != NSNotFound && recoveryIndex + 1 < arguments.count) {
        NSString *signal = arguments[recoveryIndex + 1];
        // The fixture exits itself; the harness never terminates another app.
        NSTimer *exitTimer = [NSTimer timerWithTimeInterval:0.1 repeats:YES block:^(NSTimer *timer) {
            if ([[NSFileManager defaultManager] fileExistsAtPath:signal]) {
                [timer invalidate];
                [self creditLifecycle:@"exit-observed"];
                [NSApp terminate:nil];
            }
        }];
        // Observe cooperative exit even during AppKit tracking/modal loops.
        // Still execute termination on the provider's own main thread.
        [[NSRunLoop mainRunLoop] addTimer:exitTimer forMode:NSRunLoopCommonModes];
    }
    if ([arguments containsObject:@"--document-range-fixture"]) {
        // 1,100,000 ASCII units plus a known multi-unit marker. Construct
        // synthetic content only in the provider, never in the reader.
        NSMutableString *document = [[@"" stringByPaddingToLength:1100000
            withString:@"x" startingAtIndex:0] mutableCopy];
        // Separate layout control; same length and exact marker coordinates,
        // with LF at every 80th UTF-16 unit. Never modify the original fixture.
        BOOL shortLines = [arguments containsObject:@"--document-credit-short-lines"];
        if (shortLines) {
            if (![arguments containsObject:@"--document-credit-fixture-directory"]) {
                [NSApp terminate:nil]; return;
            }
            for (NSUInteger i = 79; i < 1100000; i += 80) {
                [document replaceCharactersInRange:NSMakeRange(i, 1) withString:@"\n"];
            }
        }
        [document replaceCharactersInRange:NSMakeRange(0, 5) withString:@"BEGIN"];
        [document replaceCharactersInRange:NSMakeRange(550000, 7) withString:@"A😀e\u0301אב"];
        [document replaceCharactersInRange:NSMakeRange(1099997, 3) withString:@"END"];
        text.string = document;
        [self.window makeFirstResponder:text];
        [text setSelectedRange:NSMakeRange(0,0)];
        // Isolated shared-credit fixture only. Immutable synthetic text,
        // a native root identifier and independently authored revision witness.
        // This does not establish arbitrary AX revision semantics.
        NSUInteger creditIndex = [arguments indexOfObject:@"--document-credit-fixture-directory"];
        if (creditIndex != NSNotFound && creditIndex + 1 < arguments.count) {
            if ([arguments containsObject:@"--document-mutation-directory"]) {
                [NSApp terminate:nil]; return;
            }
            text.editable = NO;
            text.accessibilityIdentifier = @"allaloud.doc.credit.root";
            NSString *journal = [arguments[creditIndex + 1] stringByAppendingPathComponent:@"revision"];
            NSString *witness = [NSString stringWithFormat:@"%d:%@:1",
                NSProcessInfo.processInfo.processIdentifier,
                shortLines ? @"immutable-credit-lines-root" : @"immutable-credit-root"];
            if (![witness writeToFile:journal atomically:YES
                encoding:NSUTF8StringEncoding error:NULL]) {
                [NSApp terminate:nil]; return;
            }
            [self beginCreditMeasurements:shortLines ? @"short-lines" : @"long-line"];
            if ([arguments containsObject:@"--document-credit-revision-fixture"]) {
                NSString *request = [arguments[creditIndex + 1] stringByAppendingPathComponent:@"revise"];
                NSString *receipt = [arguments[creditIndex + 1] stringByAppendingPathComponent:@"revised"];
                [NSTimer scheduledTimerWithTimeInterval:0.05 repeats:YES block:^(NSTimer *timer) {
                    if (![[NSFileManager defaultManager] fileExistsAtPath:request]) return;
                    [timer invalidate];
                    if (!NSApp.isActive || !self.window.isKeyWindow ||
                        self.window.firstResponder != text || text.editable) return;
                    // Retire the original witness BEFORE the provider changes
                    // its synthetic document; never present changed content as r1.
                    if (![@"revoking" writeToFile:journal atomically:YES
                        encoding:NSUTF8StringEncoding error:NULL]) return;
                    [self creditLifecycle:@"revision-started"];
                    [text.textStorage replaceCharactersInRange:NSMakeRange(0, 5)
                        withString:@"AFTER"];
                    [self creditLifecycle:@"revision-returned"];
                    if (text.string.length != 1100000 || self.window.firstResponder != text) return;
                    NSString *next = [NSString stringWithFormat:@"%d:%@:2",
                        NSProcessInfo.processInfo.processIdentifier,
                        shortLines ? @"immutable-credit-lines-root" : @"immutable-credit-root"];
                    if (![next writeToFile:journal atomically:YES
                        encoding:NSUTF8StringEncoding error:NULL]) return;
                    [@"same-length-revision-2" writeToFile:receipt atomically:YES
                        encoding:NSUTF8StringEncoding error:NULL];
                }];
            }
        }
        // Independent same-length mutation only after the original sample.
        // The journal is a test oracle, not a native production revision.
        NSUInteger mutationIndex = [arguments indexOfObject:@"--document-mutation-directory"];
        if (mutationIndex != NSNotFound && mutationIndex + 1 < arguments.count) {
            NSString *directory = arguments[mutationIndex + 1];
            NSString *request = [directory stringByAppendingPathComponent:@"mutate"];
            NSString *receipt = [directory stringByAppendingPathComponent:@"mutated"];
            [NSTimer scheduledTimerWithTimeInterval:0.1 repeats:YES block:^(NSTimer *timer) {
                if (![[NSFileManager defaultManager] fileExistsAtPath:request]) return;
                [timer invalidate];
                if (!NSApp.isActive || !self.window.isKeyWindow
                    || self.window.firstResponder != text) return;
                NSUInteger before = text.string.length;
                [text.textStorage replaceCharactersInRange:NSMakeRange(0, 5)
                    withString:@"AFTER"];
                if (text.string.length == before && text.string.length == 1100000)
                    [@"same-length" writeToFile:receipt atomically:YES
                        encoding:NSUTF8StringEncoding error:NULL];
            }];
        }
        [NSTimer scheduledTimerWithTimeInterval:25.0 repeats:NO block:^(NSTimer *timer) {
            (void)timer; [self creditLifecycle:@"autonomous-exit"]; [NSApp terminate:nil];
        }];
    }
    // Explicit independently authored rich-document fixture. Use native
    // roles, exact parent links and native string values; no reader-side
    // synthetic AOM or role substitution. The provider journal precedes
    // all acquisition. The optional revision control retires that witness
    // before changing the native value.
    if ([arguments containsObject:@"--document-linked-rich-fixture"]) {
        if (!self.creditLifecycleDirectory) { [NSApp terminate:nil]; return; }
        NSRect frame = [self.window convertRectToScreen:NSMakeRect(20,20,20,20)];
        NSAccessibilityElement *root = [NSAccessibilityElement
            accessibilityElementWithRole:@"AXDocument" frame:frame label:nil parent:self.window];
        root.accessibilityIdentifier = @"allaloud.doc.linked-rich";
        NSArray<NSString *> *values = @[@"First paragraph.", @"A😀e\u0301 אב", @"Last paragraph."];
        NSMutableArray *children = [NSMutableArray arrayWithCapacity:values.count];
        for (NSUInteger i = 0; i < values.count; ++i) {
            NSAccessibilityElement *paragraph = [NSAccessibilityElement
                accessibilityElementWithRole:@"AXParagraph" frame:frame label:nil parent:root];
            paragraph.accessibilityIdentifier = [NSString stringWithFormat:@"rich-paragraph-%lu", (unsigned long)i];
            paragraph.accessibilityValue = values[i];
            paragraph.accessibilityChildren = @[];
            [children addObject:paragraph];
        }
        root.accessibilityChildren = children;
        self.window.accessibilityChildren = @[button, root];
        if (![self.window makeFirstResponder:button]) { [NSApp terminate:nil]; return; }
        NSString *journal = [self.creditLifecycleDirectory stringByAppendingPathComponent:@"rich-revision"];
        NSString *witness = [NSString stringWithFormat:@"%d:linked-rich:1", NSProcessInfo.processInfo.processIdentifier];
        if (![witness writeToFile:journal atomically:YES encoding:NSUTF8StringEncoding error:NULL]) {
            [NSApp terminate:nil]; return;
        }
        if ([arguments containsObject:@"--document-linked-rich-revision"]) {
            NSString *request = [self.creditLifecycleDirectory stringByAppendingPathComponent:@"rich-revise"];
            NSAccessibilityElement *middle = children[1];
            NSTimer *revisionTimer = [NSTimer timerWithTimeInterval:0.05 repeats:YES block:^(NSTimer *timer) {
                if (![[NSFileManager defaultManager] fileExistsAtPath:request]) return;
                [timer invalidate];
                if (!NSApp.isActive || !self.window.isKeyWindow ||
                    self.window.firstResponder != button) return;
                if (![@"revoking" writeToFile:journal atomically:YES encoding:NSUTF8StringEncoding error:NULL]) return;
                // Same-length and same-tree change, not detectable from
                // structural count or a guessed successor revision.
                middle.accessibilityValue = @"B😀e\u0301 אב";
                NSString *next = [NSString stringWithFormat:@"%d:linked-rich:2", NSProcessInfo.processInfo.processIdentifier];
                if (![next writeToFile:journal atomically:YES encoding:NSUTF8StringEncoding error:NULL]) return;
                [self creditLifecycle:@"rich-revised"];
            }];
            [[NSRunLoop mainRunLoop] addTimer:revisionTimer forMode:NSRunLoopCommonModes];
        }
        [NSTimer scheduledTimerWithTimeInterval:25.0 repeats:NO block:^(NSTimer *timer) {
            (void)timer; [self creditLifecycle:@"autonomous-exit"]; [NSApp terminate:nil];
        }];
    }
    if ([arguments containsObject:@"--document-structure-fixture"]) {
        // Independently generated provider-side accessibility elements. The
        // reader never receives a complete tree or an oracle copy.
        NSRect frame = [self.window convertRectToScreen:NSMakeRect(20, 20, 20, 20)];
        NSAccessibilityElement *root = [NSAccessibilityElement
            accessibilityElementWithRole:NSAccessibilityGroupRole frame:frame
            label:@"Structure fixture" parent:self.window];
        root.accessibilityIdentifier = @"allaloud.doc.structure";
        NSMutableArray *groups = [NSMutableArray arrayWithCapacity:4];
        for (NSNumber *size in @[@10000, @25000, @100001]) {
            NSUInteger count = size.unsignedIntegerValue;
            NSAccessibilityElement *group = [NSAccessibilityElement
                accessibilityElementWithRole:NSAccessibilityGroupRole frame:frame
                label:@"Wide fixture" parent:root];
            group.accessibilityIdentifier = [NSString stringWithFormat:@"wide-%lu", (unsigned long)count];
            NSMutableArray *children = [NSMutableArray arrayWithCapacity:count];
            for (NSUInteger i = 0; i < count; ++i) {
                NSAccessibilityElement *leaf = [NSAccessibilityElement
                    accessibilityElementWithRole:NSAccessibilityStaticTextRole frame:frame
                    label:@"Synthetic node" parent:group];
                leaf.accessibilityIdentifier = [NSString stringWithFormat:@"leaf-%lu-%lu",
                    (unsigned long)count, (unsigned long)i];
                [children addObject:leaf];
            }
            group.accessibilityChildren = children;
            [groups addObject:group];
        }
        NSAccessibilityElement *parent = root;
        for (NSUInteger depth = 0; depth <= 160; ++depth) {
            NSAccessibilityElement *node = [NSAccessibilityElement
                accessibilityElementWithRole:NSAccessibilityGroupRole frame:frame
                label:@"Deep fixture" parent:parent];
            node.accessibilityIdentifier = [NSString stringWithFormat:@"deep-%lu", (unsigned long)depth];
            if (depth == 0) [groups addObject:node];
            else parent.accessibilityChildren = @[node];
            parent = node;
        }
        parent.accessibilityChildren = @[];
        root.accessibilityChildren = groups;
        self.window.accessibilityChildren = @[button, root];
        [self.window makeFirstResponder:button];
        // Explicit independent structure-demand witness. The ordinary
        // exhaustive fixture is unchanged. A same-count reorder invalidates
        // the original witness BEFORE mutating the actual provider children.
        if ([arguments containsObject:@"--document-structure-demand"]) {
            if (!self.creditLifecycleDirectory ||
                [arguments containsObject:@"--document-structure-full"]) {
                [NSApp terminate:nil]; return;
            }
            NSString *journal = [self.creditLifecycleDirectory stringByAppendingPathComponent:@"structure-revision"];
            NSString *witness = [NSString stringWithFormat:@"%d:structure-root:1",
                NSProcessInfo.processInfo.processIdentifier];
            if (![witness writeToFile:journal atomically:YES encoding:NSUTF8StringEncoding error:NULL]) {
                [NSApp terminate:nil]; return;
            }
            NSString *request = [self.creditLifecycleDirectory stringByAppendingPathComponent:@"structure-revise"];
            NSAccessibilityElement *wide = groups[2];
            NSTimer *revisionTimer = [NSTimer timerWithTimeInterval:0.05 repeats:YES block:^(NSTimer *timer) {
                if (![[NSFileManager defaultManager] fileExistsAtPath:request]) return;
                [timer invalidate];
                if (!NSApp.isActive || !self.window.isKeyWindow ||
                    self.window.firstResponder != button) return;
                if (![@"revoking" writeToFile:journal atomically:YES encoding:NSUTF8StringEncoding error:NULL]) return;
                NSMutableArray *items = [wide.accessibilityChildren mutableCopy];
                if (items.count != 100001) return;
                [items exchangeObjectAtIndex:50000 withObjectAtIndex:50001];
                wide.accessibilityChildren = items;
                NSString *next = [NSString stringWithFormat:@"%d:structure-root:2",
                    NSProcessInfo.processInfo.processIdentifier];
                if (![next writeToFile:journal atomically:YES encoding:NSUTF8StringEncoding error:NULL]) return;
                [self creditLifecycle:@"structure-revised"];
            }];
            [[NSRunLoop mainRunLoop] addTimer:revisionTimer forMode:NSRunLoopCommonModes];
        }

        [NSTimer scheduledTimerWithTimeInterval:([arguments containsObject:@"--document-structure-full"] ? 660.0 : 25.0) repeats:NO block:^(NSTimer *timer) {
            (void)timer; [NSApp terminate:nil];
        }];
    }
    NSUInteger scalarIndex = [arguments indexOfObject:@"--typed-scalar-revision-directory"];
    if (scalarIndex != NSNotFound && scalarIndex + 1 < arguments.count) {
        // Explicit scalar qualification only; no OS command is injected.
        // The provider owns this witness, and retires it BEFORE any title
        // change. Do not combine with the document or timed focus modes.
        if ([arguments containsObject:@"--document-range-fixture"] ||
            [arguments containsObject:@"--document-structure-fixture"] ||
            [arguments containsObject:@"--typed-focus-switch-file"] ||
            [arguments containsObject:@"--scenario"]) {
            [NSApp terminate:nil]; return;
        }
        self.creditLifecycleDirectory = arguments[scalarIndex + 1];
        button.accessibilityIdentifier = @"allaloud.fixture.scalar-button";
        if (![self.window makeFirstResponder:button]) { [NSApp terminate:nil]; return; }
        NSString *journal = [self.creditLifecycleDirectory stringByAppendingPathComponent:@"scalar-revision"];
        NSString *witness = [NSString stringWithFormat:@"%d:scalar-button:1", NSProcessInfo.processInfo.processIdentifier];
        if (![witness writeToFile:journal atomically:YES encoding:NSUTF8StringEncoding error:NULL]) {
            [NSApp terminate:nil]; return;
        }
        [NSTimer scheduledTimerWithTimeInterval:25.0 repeats:NO block:^(NSTimer *timer) {
            (void)timer; [self creditLifecycle:@"autonomous-exit"]; [NSApp terminate:nil];
        }];
        NSString *revise = [self.creditLifecycleDirectory stringByAppendingPathComponent:@"scalar-revise"];
        NSTimer *revisionTimer = [NSTimer timerWithTimeInterval:0.01 repeats:YES block:^(NSTimer *timer) {
            if (![[NSFileManager defaultManager] fileExistsAtPath:revise]) return;
            [timer invalidate];
            if (!NSApp.isActive || !self.window.isKeyWindow || self.window.firstResponder != button) return;
            if (![@"revoking" writeToFile:journal atomically:YES encoding:NSUTF8StringEncoding error:NULL]) return;
            button.title = @"Updated sample";
            NSAccessibilityPostNotification(button, NSAccessibilityTitleChangedNotification);
            NSString *next = [NSString stringWithFormat:@"%d:scalar-button:2", NSProcessInfo.processInfo.processIdentifier];
            if (![next writeToFile:journal atomically:YES encoding:NSUTF8StringEncoding error:NULL]) return;
            [self creditLifecycle:@"scalar-revised"];
        }];
        [[NSRunLoop mainRunLoop] addTimer:revisionTimer forMode:NSRunLoopCommonModes];
    }
    NSUInteger readyIndex = [arguments indexOfObject:@"--ready-file"];
    if (readyIndex != NSNotFound && readyIndex + 1 < arguments.count) {
        NSString *pid = [NSString stringWithFormat:@"%d", NSProcessInfo.processInfo.processIdentifier];
        if (![pid writeToFile:arguments[readyIndex + 1] atomically:YES encoding:NSUTF8StringEncoding error:NULL]) {
            [NSApp terminate:nil];
            return;
        }
    }
    if ([arguments containsObject:@"--recovery-fixture"]) {
        [NSTimer scheduledTimerWithTimeInterval:20.0 repeats:NO block:^(NSTimer *timer) {
            (void)timer;
            [NSApp terminate:nil];
        }];
    }
    NSUInteger typedIndex = [arguments indexOfObject:@"--typed-focus-switch-file"];
    if (typedIndex != NSNotFound && typedIndex + 1 < arguments.count) {
        NSString *journal = arguments[typedIndex + 1];
        // Only the fixture changes its own first responder. No external
        // input, activation, or unrelated application access.
        NSUInteger triggerIndex = [arguments indexOfObject:@"--typed-focus-switch-trigger"];
        if (triggerIndex != NSNotFound && triggerIndex + 1 < arguments.count) {
            NSString *trigger = arguments[triggerIndex + 1];
            NSTimer *switchTimer = [NSTimer timerWithTimeInterval:0.05 repeats:YES block:^(NSTimer *timer) {
                if (![[NSFileManager defaultManager] fileExistsAtPath:trigger]) return;
                [timer invalidate];
                if (NSApp.isActive && self.window.isKeyWindow
                    && [self.window makeFirstResponder:check]) {
                    [@"checkbox" writeToFile:journal atomically:YES
                        encoding:NSUTF8StringEncoding error:NULL];
                }
            }];
            [[NSRunLoop mainRunLoop] addTimer:switchTimer forMode:NSRunLoopCommonModes];
        } else {
            [NSTimer scheduledTimerWithTimeInterval:2.5 repeats:NO block:^(NSTimer *timer) {
                (void)timer;
                if (NSApp.isActive && self.window.isKeyWindow
                    && [self.window makeFirstResponder:check]) {
                    [@"checkbox" writeToFile:journal atomically:YES
                        encoding:NSUTF8StringEncoding error:NULL];
                }
            }];
        }
    }
    if ([NSProcessInfo.processInfo.arguments containsObject:@"--scenario"]) {
        // Only change this synthetic app's own controls; never steal focus back.
        __block NSUInteger step = 0;
        // Allow the initial LaunchServices activation to settle, but do not
        // reactivate after the user leaves the scenario.
        [NSTimer scheduledTimerWithTimeInterval:1.5 repeats:YES block:^(NSTimer *timer) {
            if (!NSApp.isActive || !self.window.isKeyWindow) {
                if (step > 0) [timer invalidate];
                return;
            }
            switch (step++) {
                case 0: [self.window makeFirstResponder:button]; break;
                case 1: check.state = NSControlStateValueOff; [self.window makeFirstResponder:check]; break;
                case 2: check.state = NSControlStateValueOn; break;
                case 3: [self.window makeFirstResponder:secure]; break;
                case 4: [self.window makeFirstResponder:text]; [text setSelectedRange:NSMakeRange(0,0)]; break;
                case 5: [text setSelectedRange:NSMakeRange(6,0)]; break;
                case 6: [text setSelectedRange:NSMakeRange(6,4)]; break;
                case 7: [text setSelectedRange:[text.string rangeOfString:@"\U0001F600"]]; break;
                case 8: [text setSelectedRange:[text.string rangeOfString:@"\u05d0\u05d1\u05d2"]]; break;
                case 9: {
                    NSUInteger anchor = [text.string rangeOfString:@"wrap-anchor"].location;
                    if (anchor == NSNotFound) break;
                    NSUInteger caret = anchor + 2;
                    [text setSelectedRange:NSMakeRange(caret, 0)];
                    [text scrollRangeToVisible:NSMakeRange(caret, 0)];
                    NSLayoutManager *layout = text.layoutManager;
                    [layout ensureLayoutForTextContainer:text.textContainer];
                    NSUInteger glyph = [layout glyphIndexForCharacterAtIndex:caret];
                    NSRange glyphRange;
                    (void)[layout lineFragmentRectForGlyphAtIndex:glyph effectiveRange:&glyphRange];
                    NSRange line = [layout characterRangeForGlyphRange:glyphRange actualGlyphRange:NULL];
                    NSRange logical = [text.string lineRangeForRange:NSMakeRange(caret, 0)];
                    if (self.lineFile && line.length < logical.length) {
                        NSString *record = [NSString stringWithFormat:
                          @"{\"event\":\"wrapped_line\",\"caret_utf16\":%lu,\"start_utf16\":%lu,\"length_utf16\":%lu}",
                          (unsigned long)caret, (unsigned long)line.location, (unsigned long)line.length];
                        NSString *logicalRecord = [NSString stringWithFormat:
                          @"{\"event\":\"wrapped_line\",\"caret_utf16\":%lu,\"start_utf16\":%lu,\"length_utf16\":%lu}",
                          (unsigned long)caret, (unsigned long)logical.location, (unsigned long)logical.length];
                        NSString *oracle = [NSString stringWithFormat:@"%@\n%@\n", record, logicalRecord];
                        [oracle writeToFile:self.lineFile atomically:YES encoding:NSUTF8StringEncoding error:NULL];
                    }
                    break;
                }
                case 10: {
                    NSString *padding = [@"" stringByPaddingToLength:24000 withString:@"Synthetic filler line.\n" startingAtIndex:0];
                    text.string = [padding stringByAppendingString:@"\nAllAloud bounded large document line.\n"];
                    NSRange marker = [text.string rangeOfString:@"AllAloud bounded large document line."];
                    if (marker.location != NSNotFound) {
                        NSRange caret = NSMakeRange(marker.location + 3, 0);
                        [text setSelectedRange:caret];
                        [text scrollRangeToVisible:caret];
                    }
                    break;
                }
                case 11: check.state = NSControlStateValueOff; [self.window makeFirstResponder:check]; break;
                default: [timer invalidate]; break;
            }
        }];
        // Autonomous cleanup even if the harness is interrupted or no desktop is active.
        [NSTimer scheduledTimerWithTimeInterval:32.0 repeats:NO block:^(NSTimer *timer) {
            (void)timer;
            [NSApp terminate:nil];
        }];
    }
}
- (BOOL)applicationShouldTerminateAfterLastWindowClosed:(NSApplication *)sender {
    (void)sender; return YES;
}
@end

int main(void) {
    @autoreleasepool {
        NSApplication *app = NSApplication.sharedApplication;
        [app setActivationPolicy:NSApplicationActivationPolicyRegular];
        __attribute__((objc_precise_lifetime)) FixtureDelegate *delegate = [[FixtureDelegate alloc] init];
        app.delegate = delegate;
        [app run];
        [delegate creditLifecycle:@"run-returned"];
    }
    return 0;
}
