// Finder private-beta entry: launches the bundled AllAloud Control Center
// (`allaloud-macos-ui --control-center`), which starts strictly OFF by default
// until the user explicitly chooses Start AllAloud Session.
#include <mach-o/dyld.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>
int main(void) {
    uint32_t size = 0;
    char probe = 0;
    if (_NSGetExecutablePath(&probe, &size) != -1 || size == 0 || size > 65536) return 1;
    char *path = malloc(size);
    if (!path) return 1;
    if (_NSGetExecutablePath(path, &size) != 0) { free(path); return 1; }
    char *resolved = realpath(path, NULL);
    free(path);
    if (!resolved) return 1;
    char *separator = strrchr(resolved, '/');
    if (!separator) { free(resolved); return 1; }
    *separator = '\0';
    static const char suffix[] = "/allaloud-macos-ui";
    const size_t length = strlen(resolved) + sizeof suffix;
    char *helper = malloc(length);
    if (!helper) { free(resolved); return 1; }
    (void)snprintf(helper, length, "%s%s", resolved, suffix);
    free(resolved);
    char mode[] = "--control-center";
    char *const args[] = {helper, mode, NULL};
    execv(helper, args);
    fputs("AllAloud Private Beta could not start its bundled Control Center.\n", stderr);
    free(helper);
    return 1;
}
