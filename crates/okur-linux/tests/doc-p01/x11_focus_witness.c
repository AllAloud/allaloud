/* Fixture-only, passive X11 focus and window lifetime observations.
 * XRes mode independently checks local X client PID, never _NET_WM_PID.
 * Only the two explicitly supplied disposable fixture windows are observed.
 */
#include <X11/Xlib.h>
#ifdef ALLALOUD_HAVE_XRES
#include <X11/extensions/XRes.h>
#endif
#include <errno.h>
#include <sys/types.h>
#include <poll.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

static int x_error;
static int on_error(Display *display, XErrorEvent *event) {
    (void)display; (void)event;
    x_error = 1;
    return 0;
}
static unsigned long number(const char *str) {
    char *end = NULL;
    errno = 0;
    unsigned long value = strtoul(str, &end, 10);
    return errno || end == str || *end ? 0 : value;
}
#ifdef ALLALOUD_HAVE_XRES
static int client_matches(Display *display, Window window, unsigned long expected) {
    XResClientIdSpec spec = { .client = window, .mask = XRES_CLIENT_ID_PID_MASK };
    XResClientIdValue *ids = NULL;
    long count = 0;
    int result = 0;
    if (XResQueryClientIds(display, 1, &spec, &count, &ids) != Success)
        return 0;
    /* A single PID requested for one local client. Ambiguity fails closed. */
    if (count == 1 && ids && ids[0].spec.mask == XRES_CLIENT_ID_PID_MASK) {
        pid_t pid = XResGetClientPid(&ids[0]);
        result = pid > 0 && (unsigned long)pid == expected;
    }
    XResClientIdsDestroy(count, ids);
    return result;
}
#endif
int main(int argc, char **argv) {
    if (argc != 4 || !getenv("ALLALOUD_FIXTURE_FOCUS")) return 2;
    Window first = number(argv[1]), second = number(argv[2]);
    unsigned long pid = number(argv[3]);
    if (first <= 1 || second <= 1 || first == second || !pid) return 2;
    Display *display = XOpenDisplay(NULL);
    if (!display) return 3;
    XSetErrorHandler(on_error);
#ifdef ALLALOUD_HAVE_XRES
    int major = 0, minor = 0;
    if (!XResQueryVersion(display, &major, &minor) ||
        (major < 1 || (major == 1 && minor < 2)) ||
        !client_matches(display, first, pid) ||
        !client_matches(display, second, pid)) {
        fputs("XRes local client identity unavailable or mismatched\n", stderr);
        XCloseDisplay(display);
        return 4;
    }
    if (x_error) { XCloseDisplay(display); return 4; }
    printf("identity %lu\n", pid);
#else
    puts("identity unavailable");
#endif
    XSelectInput(display, first, FocusChangeMask | StructureNotifyMask);
    XSelectInput(display, second, FocusChangeMask | StructureNotifyMask);
    XSync(display, False);
    if (x_error) { XCloseDisplay(display); return 5; }
    puts("ready");
    fflush(stdout);
    /* Strictly finite fixture: no input grabs or keyboard event selection.
     * EOF on stdin stops the witness; supervisor supplies a total deadline. */
    unsigned int delivered = 0;
    while (delivered < 64) {
        struct pollfd fds[2] = {
            { .fd = ConnectionNumber(display), .events = POLLIN },
            { .fd = 0, .events = POLLIN | POLLHUP }
        };
        if (!XPending(display)) {
            int rc = poll(fds, 2, 2000);
            if (rc < 0 && errno == EINTR) continue;
            if (rc == 0) continue;
            if (rc < 0 || fds[1].revents) break;
            if (fds[0].revents & (POLLERR | POLLHUP | POLLNVAL)) break;
        }
        XEvent event;
        XNextEvent(display, &event);
        /* Server-generated events only. Never accept a client SendEvent. */
        if (event.xany.send_event) continue;
        const char *kind = NULL;
        Window window = None;
        if (event.type == FocusIn || event.type == FocusOut) {
            kind = event.type == FocusIn ? "in" : "out";
            window = event.xfocus.window;
        } else if (event.type == DestroyNotify) {
            kind = "destroy";
            window = event.xdestroywindow.window;
        }
        if (kind && (window == first || window == second)) {
            printf("%s %lu\n", kind, window);
            fflush(stdout);
            ++delivered;
        }
    }
    XCloseDisplay(display);
    return delivered == 64 ? 6 : 0;
}
