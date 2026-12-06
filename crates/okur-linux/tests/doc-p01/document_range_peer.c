/* DOC-P01: synthetic D-Bus AT-SPI-shaped range peer. No desktop registration,
 * input interception or user data. This is protocol evidence, not C1 authority. */
#include <gio/gio.h>
#include <stdio.h>
#include <string.h>

#define BUS "org.allaloud.DocumentFixture"
#define ROOT "/org/allaloud/DocumentFixture"
#define CHILDREN 100001
#define TEXT_CHARS 600000
#define MAX_RANGE 1024
#define CONTROL "org.allaloud.FixtureControl"

static guint revision = 1;
static guint pending = 0;
static guint mode = 0;
static guint action_calls = 0;
static guint state_calls = 0;
static GDBusMethodInvocation *held_state = NULL;
static GMainLoop *fixture_loop = NULL;
static gboolean retire_fixture(gpointer data) {
    (void)data;
    g_main_loop_quit(fixture_loop);
    return G_SOURCE_REMOVE;
}

typedef struct {
    GDBusMethodInvocation *invocation;
    gchar *text;
} Delayed;

static Delayed *held_reply = NULL;
/* Only for the bounded isolated serial-correlation fixture. */
static Delayed *held_batch[3] = {NULL, NULL, NULL};
static guint held_count = 0;

static gboolean deliver(gpointer data) {
    Delayed *reply = data;
    g_dbus_method_invocation_return_value(reply->invocation, g_variant_new("(s)", reply->text));
    g_object_unref(reply->invocation);
    g_free(reply->text);
    g_free(reply);
    --pending;
    return G_SOURCE_REMOVE;
}

static GVariant *state_reply(gsize words, gboolean changed) {
    guint32 state[] = { (1u << 8) | (1u << 12) | (1u << 24) | (1u << 30), 0u, 0u };
    if (changed) state[0] &= ~(1u << 12);
    return g_variant_new("(@au)", g_variant_new_fixed_array(G_VARIANT_TYPE_UINT32,
        state, words, sizeof(guint32)));
}

static const char xml[] =
    "<node><interface name='org.a11y.atspi.Accessible'>"
    "<property name='ChildCount' type='i' access='read'/>"
    "<property name='Name' type='s' access='read'/>"
    "<method name='GetRole'><arg type='u' direction='out'/></method>"
    "<method name='GetState'><arg type='au' direction='out'/></method>"
    "<method name='GetChildAtIndex'><arg type='i' direction='in'/>"
    "<arg type='(so)' direction='out'/></method></interface>"
    "<interface name='org.a11y.atspi.Text'>"
    "<property name='CharacterCount' type='i' access='read'/>"
    "<method name='GetText'><arg type='i' direction='in'/>"
    "<arg type='i' direction='in'/><arg type='s' direction='out'/>"
    "</method></interface>"
    "<interface name='org.a11y.atspi.Action'>"
    "<method name='DoAction'><arg type='i' direction='in'/>"
    "<arg type='b' direction='out'/></method></interface>"
    "<interface name='org.allaloud.FixtureControl'>"
    "<property name='ActionCalls' type='u' access='read'/>"
    "<property name='StateCalls' type='u' access='read'/>"
    "<property name='Revision' type='u' access='read'/>"
    "<property name='Pending' type='u' access='read'/>"
    "<method name='Advance'/>"
    "<method name='EmitBoundaries'/>"
    "<method name='EmitOneBoundary'/>"
    "<method name='Retire'/>"
    "<method name='Release'/>"
    "<method name='SetMode'><arg type='u' direction='in'/></method>"
    "</interface></node>";

static void method(GDBusConnection *connection, const gchar *sender,
                   const gchar *path, const gchar *interface,
                   const gchar *name, GVariant *args,
                   GDBusMethodInvocation *invocation, gpointer data) {
    (void)sender; (void)path; (void)interface; (void)data;
    gint start, end;
    if (!strcmp(interface, CONTROL)) {
        if (!strcmp(name, "Retire")) {
            g_dbus_method_invocation_return_value(invocation, NULL);
            g_timeout_add(25, retire_fixture, NULL);
            return;
        }
        if (!strcmp(name, "Release")) {
            if (held_count != 0) {
                while (held_count != 0) {
                    Delayed *reply = held_batch[--held_count];
                    held_batch[held_count] = NULL;
                    deliver(reply);
                }
                g_dbus_method_invocation_return_value(invocation, NULL);
                return;
            }
            if (held_state) {
                GDBusMethodInvocation *reply = held_state;
                held_state = NULL;
                g_dbus_method_invocation_return_value(reply, state_reply(2, FALSE));
                g_object_unref(reply);
                --pending;
                g_dbus_method_invocation_return_value(invocation, NULL);
                return;
            }
            if (!held_reply) {
                g_dbus_method_invocation_return_dbus_error(invocation,
                    "org.freedesktop.DBus.Error.InvalidArgs", "No held fixture reply");
                return;
            }
            Delayed *reply = held_reply;
            held_reply = NULL;
            deliver(reply);
            g_dbus_method_invocation_return_value(invocation, NULL);
            return;
        }
        if (!strcmp(name, "EmitBoundaries") || !strcmp(name, "EmitOneBoundary")) {
            /* Bounded ordinary fixture workload; actual AT-SPI signals. */
            guint count = !strcmp(name, "EmitOneBoundary") ? 1 : 128;
            for (guint i = 0; i < count; ++i) {
                const gchar *member = i % 2 ? "PropertyChange" : "StateChanged";
                const gchar *detail = i % 4 == 0 ? "defunct" :
                    i % 4 == 1 ? "accessible-role" :
                    i % 4 == 2 ? "fixture-unknown-state" : "accessible-parent";
                GError *error = NULL;
                if (!g_dbus_connection_emit_signal(connection, NULL, ROOT,
                        "org.a11y.atspi.Event.Object", member,
                        g_variant_new("(siiv@a{sv})", detail, 1, 0,
                            g_variant_new_int32(0),
                            g_variant_new_array(G_VARIANT_TYPE("{sv}"), NULL, 0)),
                        &error)) {
                    g_dbus_method_invocation_return_gerror(invocation, error);
                    g_error_free(error);
                    return;
                }
            }
            g_dbus_method_invocation_return_value(invocation, NULL);
            return;
        }
        if (!strcmp(name, "Advance")) {
            ++revision;
            g_dbus_method_invocation_return_value(invocation, NULL);
            return;
        }
        if (!strcmp(name, "SetMode")) {
            g_variant_get(args, "(u)", &mode);
            state_calls = 0;
            g_dbus_method_invocation_return_value(invocation, NULL);
            return;
        }
    } else if (!strcmp(interface, "org.a11y.atspi.Action") && !strcmp(name, "DoAction")) {
        g_variant_get(args, "(i)", &start);
        const gchar *journal = g_getenv("ALLALOUD_FIXTURE_ACTION_JOURNAL");
        if (start != 0 || !journal || ++action_calls != 1) {
            g_dbus_method_invocation_return_value(invocation, g_variant_new("(b)", FALSE));
            return;
        }
        if (!g_getenv("ALLALOUD_FIXTURE_RECEIPT_ONLY") &&
            !g_file_set_contents(journal, "1\n", -1, NULL)) {
            g_dbus_method_invocation_return_value(invocation, g_variant_new("(b)", FALSE));
            return;
        }
        g_dbus_method_invocation_return_value(invocation, g_variant_new("(b)", TRUE));
        return;
    } else if (!strcmp(name, "GetState")) {
        ++state_calls;
        if (mode == 6) {
            if (pending != 0) {
                g_dbus_method_invocation_return_dbus_error(invocation,
                    "org.freedesktop.DBus.Error.LimitsExceeded", "Fixture already pending");
                return;
            }
            held_state = g_object_ref(invocation);
            ++pending;
            GError *error = NULL;
            if (!g_dbus_connection_emit_signal(connection, NULL, ROOT,
                "org.a11y.atspi.Event.Object", "StateChanged",
                g_variant_new("(siiv@a{sv})", "focused", 0, 0,
                    g_variant_new_int32(0),
                    g_variant_new_array(G_VARIANT_TYPE("{sv}"), NULL, 0)), &error)) {
                g_dbus_method_invocation_return_gerror(held_state, error);
                g_clear_error(&error);
                g_clear_object(&held_state);
                --pending;
            }
            return;
        }
        g_dbus_method_invocation_return_value(invocation,
            state_reply(mode == 5 ? 1 : (mode == 8 ? 3 : 2),
                mode == 7 && state_calls % 2 == 0));
        return;
    } else if (!strcmp(name, "GetRole")) {
        g_dbus_method_invocation_return_value(invocation, g_variant_new("(u)", 43u));
        return;
    } else if (!strcmp(name, "GetChildAtIndex")) {
        g_variant_get(args, "(i)", &start);
        if (mode == 3 && start == 50000) {
            g_dbus_method_invocation_return_dbus_error(invocation,
                "org.freedesktop.DBus.Error.UnknownObject", "Fixture child disappeared");
            return;
        }
        if (start >= 0 && start < CHILDREN) {
            gchar *child = g_strdup_printf(ROOT "/child_%d", start);
            g_dbus_method_invocation_return_value(invocation,
                g_variant_new("((so))", g_dbus_connection_get_unique_name(connection), child));
            g_free(child);
            return;
        }
    } else if (!strcmp(name, "GetText")) {
        g_variant_get(args, "(ii)", &start, &end);
        if (start >= 0 && end >= start && end <= TEXT_CHARS && end - start <= MAX_RANGE) {
            /* Repeating four scalar values, including combining and RTL.
             * Generate only the requested range, not the logical string. */
            if (mode == 2) {
                gchar *oversized = g_strnfill(8192, 'x');
                g_dbus_method_invocation_return_value(invocation, g_variant_new("(s)", oversized));
                g_free(oversized);
                return;
            }
            const gunichar pattern[] = {0x05d0, 0x1f642, revision % 2 ? 0x0061 : 0x0062, 0x0301};
            GString *text = g_string_sized_new((gsize)(end - start) * 4);
            for (gint i = start; i < end; ++i)
                g_string_append_unichar(text, pattern[i % 4]);
            if ((mode == 1 || mode == 4) && pending != 0) {
                g_string_free(text, TRUE);
                g_dbus_method_invocation_return_dbus_error(invocation,
                    "org.freedesktop.DBus.Error.LimitsExceeded", "Fixture already has a pending reply");
                return;
            }
            if (mode == 9 && held_count >= G_N_ELEMENTS(held_batch)) {
                g_string_free(text, TRUE);
                g_dbus_method_invocation_return_dbus_error(invocation,
                    "org.freedesktop.DBus.Error.LimitsExceeded", "Fixture batch full");
                return;
            }
            if (mode == 1 || mode == 4 || mode == 9) {
                Delayed *reply = g_new(Delayed, 1);
                reply->invocation = g_object_ref(invocation);
                reply->text = g_string_free(text, FALSE);
                ++pending;
                if (mode == 4) held_reply = reply;
                else if (mode == 9) held_batch[held_count++] = reply;
                else g_timeout_add(500, deliver, reply);
            } else {
                g_dbus_method_invocation_return_value(invocation, g_variant_new("(s)", text->str));
                g_string_free(text, TRUE);
            }
            return;
        }
    }
    g_dbus_method_invocation_return_dbus_error(invocation,
        "org.freedesktop.DBus.Error.InvalidArgs", "Invalid fixture range");
}

static GVariant *property(GDBusConnection *connection, const gchar *sender,
                          const gchar *path, const gchar *interface,
                          const gchar *name, GError **error, gpointer data) {
    (void)connection; (void)sender; (void)path; (void)interface; (void)error; (void)data;
    if (!strcmp(name, "ActionCalls")) return g_variant_new_uint32(action_calls);
    if (!strcmp(name, "StateCalls")) return g_variant_new_uint32(state_calls);
    if (!strcmp(name, "Revision")) return g_variant_new_uint32(revision);
    if (!strcmp(name, "Pending")) return g_variant_new_uint32(pending);
    if (!strcmp(name, "Name")) return g_variant_new_string("Fixture button");
    if (!strcmp(name, "ChildCount")) return g_variant_new_int32(CHILDREN);
    if (!strcmp(name, "CharacterCount")) return g_variant_new_int32(TEXT_CHARS);
    return NULL;
}

static const GDBusInterfaceVTable vtable = {.method_call = method, .get_property = property};

int main(void) {
    if (g_strcmp0(g_getenv("ALLALOUD_ISOLATED_ATSPI_TEST"), "1") ||
        g_getenv("DISPLAY") || g_getenv("WAYLAND_DISPLAY")) return 2;
    GError *error = NULL;
    GDBusConnection *bus = g_bus_get_sync(G_BUS_TYPE_SESSION, NULL, &error);
    if (!bus) goto fail;
    GDBusNodeInfo *info = g_dbus_node_info_new_for_xml(xml, &error);
    if (!info) goto fail;
    for (guint i = 0; info->interfaces[i]; ++i)
        if (!g_dbus_connection_register_object(bus, ROOT, info->interfaces[i],
                &vtable, NULL, NULL, &error)) goto fail;
    GVariant *reply = g_dbus_connection_call_sync(bus, "org.freedesktop.DBus",
        "/org/freedesktop/DBus", "org.freedesktop.DBus", "RequestName",
        g_variant_new("(su)", g_getenv("ALLALOUD_FIXTURE_SECOND_PEER") ? BUS ".Second" : BUS, 4u), G_VARIANT_TYPE("(u)"),
        G_DBUS_CALL_FLAGS_NONE, 1000, NULL, &error);
    if (!reply) goto fail;
    guint result;
    g_variant_get(reply, "(u)", &result);
    g_variant_unref(reply);
    if (result != 1) return 3;
    puts("ready"); fflush(stdout);
    fixture_loop = g_main_loop_new(NULL, FALSE);
    g_main_loop_run(fixture_loop);
    return 0;
fail:
    if (error) g_printerr("fixture setup failed: %s\n", error->message);
    return 1;
}
