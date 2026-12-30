// A minimal CLAP host for the import crash: opens the editor, clicks, answers the file panel.
// host <clap binary> <plugin path> <file to pick> <shot prefix> [x,y ...] (editor design points)
#import <Cocoa/Cocoa.h>
#import <objc/runtime.h>
#include <clap/clap.h>
#include <dlfcn.h>
#include <pthread.h>
#include <stdatomic.h>
#define LOG(...) do { fprintf(stderr, "[host %.2f] ", CFAbsoluteTimeGetCurrent() - T0); fprintf(stderr, __VA_ARGS__); fputc('\n', stderr); } while (0)
static double T0;
static const clap_plugin_t *P;
static const clap_plugin_gui_t *G;
static atomic_bool stop_audio;
static pthread_t audio_thread;
static NSWindow *win;

// The runners have no GPU that counts as accelerated: drop that one attribute.
static id (*orig_init)(id, SEL, const uint32_t *);
static id my_init(id self, SEL s, const uint32_t *a) {
    uint32_t b[64]; int n = 0;
    for (; *a && n < 62; a++) {
        if (*a == 73) continue;
        b[n++] = *a;
        if (*a == 99 || *a == 8 || *a == 11 || *a == 12 || *a == 13 || *a == 55 || *a == 56) b[n++] = *++a;
    }
    b[n] = 0;
    id r = orig_init(self, s, b);
    LOG("pixel format %s", r ? "ok" : "NONE");
    return r;
}
// NOPANEL=n: +[NSOpenPanel openPanel] returns nil from its n-th call on. PICK: the panel picks this file.
static id (*orig_open)(id, SEL); static int nopanel, opened;
static id my_open(id c, SEL s) { opened++; if (nopanel && opened >= nopanel) { LOG("openPanel call %d -> nil", opened); return nil; }
  NSDate *a = NSDate.date; id p = orig_open(c, s); LOG("openPanel call %d: %s after %.1f s", opened, p ? "ok" : "NULL", -a.timeIntervalSinceNow); return p; }
static NSURL *picked;
static NSModalResponse my_modal(id self, SEL s) { LOG("runModal -> picks %s", picked.path.UTF8String); return NSModalResponseOK; }
static NSURL *my_url(id self, SEL s) { return picked; }
// INFRAME: once, a panel opens while the plugin draws its frame. NEST: every frame spins the run loop for a moment.
static void (*orig_flush)(id, SEL); static bool inframe_now, nest_now; static int depth;
static void my_flush(id c, SEL sel) {
    orig_flush(c, sel);
    if (inframe_now) { inframe_now = false;
        LOG("in a frame: window key %d, first responder %s", win.isKeyWindow, class_getName(win.firstResponder.class));
        NSOpenPanel *p = [NSOpenPanel openPanel];
        NSTimer *x = [NSTimer timerWithTimeInterval:3 repeats:NO block:^(NSTimer *_) { LOG("panel up, visible %d, editor key %d", p.isVisible, win.isKeyWindow); [p cancel:nil]; }];
        [NSRunLoop.mainRunLoop addTimer:x forMode:NSRunLoopCommonModes];
        LOG("runModal gave %ld", (long)[p runModal]);
    } else if (nest_now && !depth) { depth++; CFRunLoopRunInMode(kCFRunLoopDefaultMode, .02, false); depth--; }
}
static bool is_main(const clap_host_t *h) { return pthread_main_np(); }
static bool is_audio(const clap_host_t *h) { return pthread_equal(pthread_self(), audio_thread); }
static const clap_host_thread_check_t TC = {is_main, is_audio};
static void hints(const clap_host_t *h) {}
static bool resize(const clap_host_t *h, uint32_t w, uint32_t hh) { [win setContentSize:NSMakeSize(w, hh)]; return true; }
static bool yes(const clap_host_t *h) { return true; }
static void closed(const clap_host_t *h, bool d) {}
static const clap_host_gui_t HG = {hints, resize, yes, yes, closed};
static const void *ext(const clap_host_t *h, const char *id) {
    if (!strcmp(id, CLAP_EXT_THREAD_CHECK)) return &TC;
    if (!strcmp(id, CLAP_EXT_GUI)) return &HG;
    return NULL;
}
static void none(const clap_host_t *h) {}
static void callback(const clap_host_t *h) { dispatch_async(dispatch_get_main_queue(), ^{ P->on_main_thread(P); }); }
static clap_host_t H = {CLAP_VERSION_INIT, NULL, "diag", "diag", "", "1", ext, none, none, callback};
static uint32_t ev_n(const clap_input_events_t *l) { return 0; }
static const clap_event_header_t *ev_g(const clap_input_events_t *l, uint32_t i) { return NULL; }
static bool ev_p(const clap_output_events_t *l, const clap_event_header_t *e) { return true; }
static void *audio(void *x) {
    enum { N = 512 };
    static float buf[8][2][N]; float *ch[8][2]; clap_audio_buffer_t out[8] = {0}, in[8] = {0};
    const clap_plugin_audio_ports_t *ap = P->get_extension(P, CLAP_EXT_AUDIO_PORTS);
    uint32_t no = ap ? ap->count(P, false) : 1, ni = ap ? ap->count(P, true) : 0;
    if (no > 8) no = 8;
    if (ni > 8) ni = 8;
    for (int i = 0; i < 8; i++) { ch[i][0] = buf[i][0]; ch[i][1] = buf[i][1]; out[i].data32 = ch[i]; out[i].channel_count = 2; in[i] = out[i]; }
    clap_input_events_t ie = {NULL, ev_n, ev_g}; clap_output_events_t oe = {NULL, ev_p};
    clap_process_t p = {.frames_count = N, .audio_inputs = in, .audio_outputs = out, .audio_inputs_count = ni, .audio_outputs_count = no, .in_events = &ie, .out_events = &oe};
    P->start_processing(P);
    while (!atomic_load(&stop_audio)) { P->process(P, &p); p.steady_time += N; usleep(8000); }
    P->stop_processing(P);
    return NULL;
}
static void shot(NSString *name) {
    [[NSTask launchedTaskWithLaunchPath:@"/usr/sbin/screencapture" arguments:@[@"-x", name]] waitUntilExit];
}
static void later(double t, void (^b)(void)) {
    NSTimer *x = [NSTimer timerWithTimeInterval:t repeats:NO block:^(NSTimer *_) { b(); }];
    [NSRunLoop.mainRunLoop addTimer:x forMode:NSRunLoopCommonModes];
}
static void click(double x, double y, double scale) {
    NSView *root = win.contentView;
    NSPoint q = NSMakePoint(x * scale, root.bounds.size.height - y * scale);
    NSView *v = [root hitTest:q];
    LOG("click %.0f,%.0f in %s", q.x, q.y, v ? class_getName(v.class) : "nothing");
    NSEvent *(^ev)(NSEventType) = ^(NSEventType t) { return [NSEvent mouseEventWithType:t location:q modifierFlags:0 timestamp:NSProcessInfo.processInfo.systemUptime windowNumber:win.windowNumber context:nil eventNumber:1 clickCount:1 pressure:1]; };
    [v mouseMoved:ev(NSEventTypeMouseMoved)];
    later(.2, ^{ [v mouseDown:ev(NSEventTypeLeftMouseDown)]; });
    later(.4, ^{ [v mouseUp:ev(NSEventTypeLeftMouseUp)]; });
}
// What AppKit asks of a drag source when a file is dropped.
@interface FakeDrag : NSObject { @public NSPasteboard *pb; } @end
@implementation FakeDrag
- (NSPasteboard *)draggingPasteboard { return pb; }
- (NSPoint)draggingLocation { return NSMakePoint(300, 200); }
- (NSDragOperation)draggingSourceOperationMask { return NSDragOperationEvery; }
- (NSWindow *)draggingDestinationWindow { return win; }
- (NSInteger)draggingSequenceNumber { return 1; }
@end
static void drop(NSString *file) {
    NSView *v = [win.contentView hitTest:NSMakePoint(300, 200)];
    while (v && !v.registeredDraggedTypes.count) v = v.superview;
    FakeDrag *d = [FakeDrag new]; d->pb = [NSPasteboard pasteboardWithUniqueName];
    [d->pb declareTypes:@[NSFilenamesPboardType] owner:nil]; [d->pb setPropertyList:@[file] forType:NSFilenamesPboardType];
    id s = d; LOG("drop on %s: entered %lu", v ? class_getName(v.class) : "nothing", (unsigned long)[v draggingEntered:s]);
    if ([v prepareForDragOperation:s]) LOG("performed %d", [v performDragOperation:s]);
}
static void probe(const char *when) {
    @try {
        NSOpenPanel *a = [NSOpenPanel openPanel];
        NSSavePanel *b = [NSSavePanel savePanel];
        NSOpenPanel *c = [[NSOpenPanel alloc] init];
        LOG("PROBE %-22s openPanel %s  savePanel %s  alloc/init %s", when, a ? "ok" : "NULL", b ? "ok" : "NULL", c ? "ok" : "NULL");
    } @catch (NSException *e) { LOG("PROBE %s threw %s: %s", when, e.name.UTF8String, e.reason.UTF8String); }
}
static NSSavePanel *panel(void) {
    for (NSWindow *w in NSApp.windows) if ([w isKindOfClass:NSSavePanel.class] && w.visible) return (id)w;
    return nil;
}
static void uncaught(NSException *e) { LOG("UNCAUGHT %s: %s\n%s", e.name.UTF8String, e.reason.UTF8String, e.callStackSymbols.description.UTF8String); }
int main(int argc, char **argv) {
    @autoreleasepool {
        T0 = CFAbsoluteTimeGetCurrent();
        NSSetUncaughtExceptionHandler(uncaught);
        Method m = class_getInstanceMethod(NSOpenGLPixelFormat.class, @selector(initWithAttributes:));
        orig_init = (void *)method_setImplementation(m, (IMP)my_init);
        if (getenv("NOPANEL")) { nopanel = atoi(getenv("NOPANEL")); Method o = class_getClassMethod(NSOpenPanel.class, @selector(openPanel)); orig_open = (void *)method_setImplementation(o, (IMP)my_open); }
        if (getenv("PICK")) { picked = [NSURL fileURLWithPath:@(argv[3])];
            class_replaceMethod(NSOpenPanel.class, @selector(runModal), (IMP)my_modal, "q@:"); class_replaceMethod(NSOpenPanel.class, @selector(URL), (IMP)my_url, "@@:"); }
        if (getenv("INFRAME") || getenv("NEST")) { Method o = class_getInstanceMethod(NSOpenGLContext.class, @selector(flushBuffer)); orig_flush = (void *)method_setImplementation(o, (IMP)my_flush); }
        [NSApplication sharedApplication];
        NSApp.activationPolicy = NSApplicationActivationPolicyRegular;
        BOOL pr = getenv("PROBE") != NULL;
        if (!strcmp(argv[1], "-")) {
            win = [[NSWindow alloc] initWithContentRect:NSMakeRect(40, 40, 400, 300) styleMask:NSWindowStyleMaskTitled backing:NSBackingStoreBuffered defer:NO];
            [win makeKeyAndOrderFront:nil];
            probe("no plugin, at start");
            later(2, ^{ probe("no plugin, running"); dispatch_async(dispatch_get_main_queue(), ^{ probe("no plugin, main queue"); exit(0); }); });
            [NSApp run];
        }
        if (pr) probe("before loading");
        void *lib = dlopen(argv[1], RTLD_NOW);
        if (!lib) { LOG("dlopen: %s", dlerror()); return 2; }
        if (pr) probe("after dlopen");
        const clap_plugin_entry_t *e = dlsym(lib, "clap_entry");
        e->init(argv[2]);
        const clap_plugin_factory_t *f = e->get_factory(CLAP_PLUGIN_FACTORY_ID);
        P = f->create_plugin(f, &H, f->get_plugin_descriptor(f, 0)->id);
        LOG("init %d activate %d", P->init(P), P->activate(P, 48000, 1, 512));
        if (pr) probe("after init+activate");
        pthread_create(&audio_thread, NULL, audio, NULL);
        G = P->get_extension(P, CLAP_EXT_GUI);
        uint32_t w = 0, h = 0;
        LOG("gui create %d", G->create(P, CLAP_WINDOW_API_COCOA, false));
        if (pr) probe("after gui create");
        G->get_size(P, &w, &h);
        LOG("size %u x %u", w, h);
        win = [[NSWindow alloc] initWithContentRect:NSMakeRect(40, 40, w, h) styleMask:NSWindowStyleMaskTitled | NSWindowStyleMaskClosable backing:NSBackingStoreBuffered defer:NO];
        win.releasedWhenClosed = NO;
        clap_window_t cw = {.api = CLAP_WINDOW_API_COCOA, .cocoa = (__bridge void *)win.contentView};
        LOG("parent %d", G->set_parent(P, &cw));
        if (pr) probe("after set_parent");
        G->show(P);
        if (pr) { later(1, ^{ probe("editor running"); }); later(2, ^{ dispatch_async(dispatch_get_main_queue(), ^{ probe("editor, main queue"); }); }); }
        if (getenv("NEST")) later(3, ^{ nest_now = true; });
        if (getenv("INFRAME")) later(atof(getenv("INFRAME")), ^{ NSView *v = [win.contentView hitTest:NSMakePoint(300, 200)]; while (v && !v.registeredDraggedTypes.count) v = v.superview;
            LOG("first responder: %d", [win makeFirstResponder:v]); later(.5, ^{ inframe_now = true; }); });
        if (getenv("TIME")) later(6, ^{ dispatch_async(dispatch_get_main_queue(), ^{ NSDate *a = NSDate.date; id p = [NSOpenPanel openPanel]; LOG("TIMED openPanel %s after %.1f s", p ? "ok" : "NULL", -a.timeIntervalSinceNow); }); });
        [win makeKeyAndOrderFront:nil];
        [NSApp activateIgnoringOtherApps:YES];
        NSString *file = @(argv[3]), *pre = @(argv[4]);
        double scale = w / 1280.0, t = 4;
        later(3, ^{ shot([pre stringByAppendingString:@"-1.png"]); });
        for (int i = 5; i < argc; i++) {
            double x, y; sscanf(argv[i], "%lf,%lf", &x, &y);
            later(t, ^{ click(x, y, scale); });
            t += 2;
        }
        if (argc > 5) {
            later(t + 2, ^{
                shot([pre stringByAppendingString:@"-2.png"]);
                NSSavePanel *p = panel();
                LOG("panel %s, modal %d, sheet %d", p ? class_getName(p.class) : "NONE", NSApp.modalWindow != nil, p.isSheet);
                p.directoryURL = [NSURL fileURLWithPath:file];
            });
            later(t + 5, ^{ NSSavePanel *p = panel(); LOG("choose %s", p.URL.path.UTF8String ?: "(nothing)"); [p ok:nil]; });
            later(t + 8, ^{ NSSavePanel *p = panel(); LOG("panel still there: %d", p != nil); shot([pre stringByAppendingString:@"-3.png"]);
                if (p) { NSEvent *k = [NSEvent keyEventWithType:NSEventTypeKeyDown location:NSZeroPoint modifierFlags:0 timestamp:0 windowNumber:p.windowNumber context:nil characters:@"\r" charactersIgnoringModifiers:@"\r" isARepeat:NO keyCode:36]; [NSApp postEvent:k atStart:NO]; } });
            t += 14;
        }
        if (getenv("DROP")) { later(t, ^{ drop(file); }); t += 3; }
        if (getenv("WAIT")) t += atof(getenv("WAIT"));
        later(t + 2, ^{
            shot([pre stringByAppendingString:@"-4.png"]);
            LOG("SURVIVED");
            atomic_store(&stop_audio, true); pthread_join(audio_thread, NULL);
            G->destroy(P); LOG("editor closed");
            P->deactivate(P); P->destroy(P); LOG("DONE"); exit(0);
        });
        [NSApp run];
    }
}
