/* Independent cancellation oracle for the isolated synthetic range peer.
 * Cancellation of a client operation does not prove completion at the peer. */
#include <gio/gio.h>
#include <stdio.h>

#define ROOT "/org/allaloud/DocumentFixture"
#define TEXT "org.a11y.atspi.Text"
#define CONTROL "org.allaloud.FixtureControl"

typedef struct {
    GDBusConnection *bus;
    const gchar *owner;
    GCancellable *cancel;
    GError *error;
    GVariant *reply;
} Request;

static GVariant *call(GDBusConnection *bus, const gchar *owner,
                      const gchar *iface, const gchar *method,
                      GVariant *args, const GVariantType *type) {
    GError *error = NULL;
    GVariant *reply = g_dbus_connection_call_sync(bus, owner, ROOT, iface,
        method, args, type, G_DBUS_CALL_FLAGS_NO_AUTO_START, 2000, NULL, &error);
    if (!reply) {
        g_printerr("fixture call failed: %s\n", error ? error->message : "unknown");
        g_clear_error(&error);
    }
    return reply;
}

static gboolean pending(Request *request, guint32 *count) {
    GVariant *reply = call(request->bus, request->owner,
        "org.freedesktop.DBus.Properties", "Get",
        g_variant_new("(ss)", CONTROL, "Pending"), G_VARIANT_TYPE("(v)"));
    if (!reply) return FALSE;
    GVariant *value = NULL;
    g_variant_get(reply, "(v)", &value);
    gboolean valid = g_variant_is_of_type(value, G_VARIANT_TYPE_UINT32);
    if (valid) *count = g_variant_get_uint32(value);
    g_variant_unref(value);
    g_variant_unref(reply);
    return valid;
}

static gpointer worker(gpointer data) {
    Request *request = data;
    request->reply = g_dbus_connection_call_sync(request->bus, request->owner,
        ROOT, TEXT, "GetText", g_variant_new("(ii)", 0, 1024),
        G_VARIANT_TYPE("(s)"), G_DBUS_CALL_FLAGS_NO_AUTO_START, 2000,
        request->cancel, &request->error);
    return NULL;
}

int main(int argc, char **argv) {
    if (argc != 2 || !g_dbus_is_unique_name(argv[1]) ||
        g_strcmp0(g_getenv("ALLALOUD_ISOLATED_ATSPI_TEST"), "1") ||
        g_getenv("DISPLAY") || g_getenv("WAYLAND_DISPLAY")) return 2;
    GError *error = NULL;
    GDBusConnection *bus = g_bus_get_sync(G_BUS_TYPE_SESSION, NULL, &error);
    if (!bus) { g_clear_error(&error); return 3; }
    Request request = {.bus=bus,.owner=argv[1],.cancel=g_cancellable_new()};
    GVariant *mode = call(bus, argv[1], CONTROL, "SetMode",
        g_variant_new("(u)", 1u), G_VARIANT_TYPE("()"));
    if (!mode) return 4;
    g_variant_unref(mode);
    GThread *thread = g_thread_new("fixture-native-call", worker, &request);
    guint32 count = 0;
    gint64 deadline = g_get_monotonic_time()+G_TIME_SPAN_SECOND;
    gboolean observed = FALSE;
    do {
        if (!pending(&request, &count)) break;
        if (count == 1) { observed = TRUE; break; }
        g_usleep(10000);
    } while (g_get_monotonic_time()<deadline);
    gint64 cancelled = g_get_monotonic_time();
    g_cancellable_cancel(request.cancel);
    g_thread_join(thread);
    gint64 returned = g_get_monotonic_time();
    gboolean cancelled_locally = !request.reply &&
        g_error_matches(request.error, G_IO_ERROR, G_IO_ERROR_CANCELLED);
    gboolean still_pending = pending(&request, &count) && count==1;
    deadline = g_get_monotonic_time()+2*G_TIME_SPAN_SECOND;
    gboolean drained = FALSE;
    do {
        if (!pending(&request,&count)) break;
        if (count==0) { drained=TRUE; break; }
        g_usleep(10000);
    } while (g_get_monotonic_time()<deadline);
    gint64 drain_time = g_get_monotonic_time();
    if (request.reply) g_variant_unref(request.reply);
    g_clear_error(&request.error);
    g_object_unref(request.cancel);
    mode=call(bus,argv[1],CONTROL,"SetMode",g_variant_new("(u)",0u),G_VARIANT_TYPE("()"));
    if (mode) g_variant_unref(mode);
    g_object_unref(bus);
    if (!observed || !cancelled_locally || !still_pending || !drained || !mode) {
        g_printerr("FAIL: cancellation oracle: observed=%d local=%d pending=%d drained=%d\n",
            observed,cancelled_locally,still_pending,drained);
        return 5;
    }
    printf("PASS: native client cancellation returned in %.3f ms; provider still pending; independently drained after %.3f ms\n",
           (returned-cancelled)/1000.0,(drain_time-cancelled)/1000.0);
    return 0;
}

