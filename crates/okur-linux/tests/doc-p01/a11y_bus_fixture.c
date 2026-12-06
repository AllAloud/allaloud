/* Private test-session-only org.a11y.Bus address shim. The real registry
 * runs on the test's already-owned session daemon; no child bus launcher. */
#include <gio/gio.h>
#include <glib-unix.h>
#include <signal.h>
#include <stdio.h>
#include <string.h>
static const char xml[] = "<node><interface name='org.a11y.Bus'>"
    "<method name='GetAddress'><arg type='s' direction='out'/></method>"
    "</interface><interface name='org.a11y.atspi.Registry'>"
    "<method name='RegisterEvent'><arg type='s' direction='in'/>"
    "<arg type='as' direction='in'/><arg type='s' direction='in'/></method>"
    "</interface></node>";
static void method(GDBusConnection *conn, const gchar *sender, const gchar *path,
                   const gchar *iface, const gchar *name, GVariant *args,
                   GDBusMethodInvocation *invocation, gpointer data) {
    (void)conn; (void)sender; (void)path; (void)iface; (void)args; (void)data;
    if (g_getenv("ALLALOUD_FIXTURE_REGISTRY_ALIAS") &&
        !strcmp(iface, "org.a11y.atspi.Registry") &&
        !strcmp(name, "RegisterEvent")) {
        g_dbus_method_invocation_return_value(invocation, NULL);
        return;
    }
    if (!strcmp(name, "GetAddress")) {
        // Only in the disposable private fixture: release our own alias
        // before returning the real address from the still-live owner.
        const gchar *arm = g_getenv("ALLALOUD_FIXTURE_LAUNCHER_ARM");
        if (g_getenv("ALLALOUD_FIXTURE_LAUNCHER_LOSS") && arm && g_file_test(arm, G_FILE_TEST_IS_REGULAR)) {
            GError *error = NULL;
            GVariant *reply = g_dbus_connection_call_sync(conn,
                "org.freedesktop.DBus", "/org/freedesktop/DBus",
                "org.freedesktop.DBus", "ReleaseName",
                g_variant_new("(s)", "org.a11y.Bus"), G_VARIANT_TYPE("(u)"),
                G_DBUS_CALL_FLAGS_NONE, 1000, NULL, &error);
            if (!reply) g_error("fixture launcher release failed");
            guint released;
            g_variant_get(reply, "(u)", &released);
            g_variant_unref(reply);
            if (released != 1) g_error("fixture did not own launcher alias");
        }
        g_dbus_method_invocation_return_value(invocation,
            g_variant_new("(s)", g_getenv("DBUS_SESSION_BUS_ADDRESS")));
    } else
        g_dbus_method_invocation_return_dbus_error(invocation,
            "org.freedesktop.DBus.Error.UnknownMethod", "Test shim");
}
static const GDBusInterfaceVTable vtable = {.method_call = method};
static gboolean release_registry(gpointer data) {
    GDBusConnection *bus = data;
    GError *error = NULL;
    GVariant *reply = g_dbus_connection_call_sync(bus, "org.freedesktop.DBus",
        "/org/freedesktop/DBus", "org.freedesktop.DBus", "ReleaseName",
        g_variant_new("(s)", "org.a11y.atspi.Registry"), G_VARIANT_TYPE("(u)"),
        G_DBUS_CALL_FLAGS_NONE, 1000, NULL, &error);
    if (!reply) g_error("fixture registry alias release failed: %s", error->message);
    guint result;
    g_variant_get(reply, "(u)", &result);
    g_variant_unref(reply);
    if (result != 1) g_error("fixture registry alias was not released");
    return G_SOURCE_CONTINUE;
}

int main(void) {
    if (g_strcmp0(g_getenv("ALLALOUD_ISOLATED_ATSPI_TEST"), "1") ||
        g_getenv("DISPLAY") || g_getenv("WAYLAND_DISPLAY") ||
        !g_getenv("DBUS_SESSION_BUS_ADDRESS")) return 2;
    GError *error = NULL;
    GDBusConnection *bus = g_bus_get_sync(G_BUS_TYPE_SESSION, NULL, &error);
    if (!bus) goto fail;
    GDBusNodeInfo *info = g_dbus_node_info_new_for_xml(xml, &error);
    if (!info) goto fail;
    if (!g_dbus_connection_register_object(bus, "/org/a11y/bus", info->interfaces[0],
                &vtable, NULL, NULL, &error)) goto fail;
    GVariant *reply = g_dbus_connection_call_sync(bus, "org.freedesktop.DBus",
        "/org/freedesktop/DBus", "org.freedesktop.DBus", "RequestName",
        g_variant_new("(su)", "org.a11y.Bus", 4u), G_VARIANT_TYPE("(u)"),
        G_DBUS_CALL_FLAGS_NONE, 1000, NULL, &error);
    if (!reply) goto fail;
    guint result;
    g_variant_get(reply, "(u)", &result);
    g_variant_unref(reply);
    if (result != 1) return 3;
    if (g_getenv("ALLALOUD_FIXTURE_REGISTRY_ALIAS")) {
        if (!g_dbus_connection_register_object(bus, "/org/a11y/atspi/registry", info->interfaces[1],
                    &vtable, NULL, NULL, &error)) goto fail;
        reply = g_dbus_connection_call_sync(bus, "org.freedesktop.DBus",
            "/org/freedesktop/DBus", "org.freedesktop.DBus", "RequestName",
            g_variant_new("(su)", "org.a11y.atspi.Registry", 4u), G_VARIANT_TYPE("(u)"),
            G_DBUS_CALL_FLAGS_NONE, 1000, NULL, &error);
        if (!reply) goto fail;
        g_variant_get(reply, "(u)", &result);
        g_variant_unref(reply);
        if (result != 1) return 3;
        g_unix_signal_add(SIGUSR2, release_registry, bus);
    }
    puts("ready"); fflush(stdout);
    g_main_loop_run(g_main_loop_new(NULL,FALSE));
    return 0;
fail:
    if (error) g_printerr("shim setup failed: %s\n",error->message);
    return 1;
}
