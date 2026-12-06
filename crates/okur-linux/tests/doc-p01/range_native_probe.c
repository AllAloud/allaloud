/* Independent fixture oracle: full indexed traversal over one persistent
 * GDBus connection. Not a production transport or resource reservation. */
#include <gio/gio.h>
#include <stdio.h>
#include <string.h>
#define ROOT "/org/allaloud/DocumentFixture"
#define ACC "org.a11y.atspi.Accessible"
#define TEXT "org.a11y.atspi.Text"
#define CHILDREN 100001

static GVariant *call(GDBusConnection *bus, const char *owner, const char *interface,
                      const char *method, GVariant *args, const GVariantType *type) {
    GError *error = NULL;
    GVariant *reply = g_dbus_connection_call_sync(bus, owner, ROOT, interface, method,
        args, type, G_DBUS_CALL_FLAGS_NO_AUTO_START, 2000, NULL, &error);
    if (!reply) {
        g_printerr("fixture call failed: %s\n", error ? error->message : "unknown");
        g_clear_error(&error);
    }
    return reply;
}
int main(int argc, char **argv) {
    if (argc != 2 || !g_dbus_is_unique_name(argv[1]) ||
        g_strcmp0(g_getenv("ALLALOUD_ISOLATED_ATSPI_TEST"), "1") ||
        g_getenv("DISPLAY") || g_getenv("WAYLAND_DISPLAY")) return 2;
    GError *error = NULL;
    GDBusConnection *bus = g_bus_get_sync(G_BUS_TYPE_SESSION, NULL, &error);
    if (!bus) { g_clear_error(&error); return 3; }
    gsize max_body = 0;
    gint64 max_us = 0, start = g_get_monotonic_time();
    for (gint i = 0; i < CHILDREN; ++i) {
        gint64 before = g_get_monotonic_time();
        GVariant *reply = call(bus, argv[1], ACC, "GetChildAtIndex",
            g_variant_new("(i)", i), G_VARIANT_TYPE("((so))"));
        if (!reply) return 4;
        gint64 us = g_get_monotonic_time() - before;
        if (us > max_us) max_us = us;
        gsize bytes = g_variant_get_size(reply);
        if (bytes > max_body) max_body = bytes;
        const gchar *sender, *path;
        g_variant_get(reply, "((&s&o))", &sender, &path);
        gchar expected[128];
        g_snprintf(expected, sizeof expected, ROOT "/child_%d", i);
        gboolean valid = !strcmp(sender, argv[1]) && !strcmp(path, expected) && bytes <= 1024;
        g_variant_unref(reply);
        if (!valid) { g_printerr("child identity/order mismatch at %d\n", i); return 5; }
    }
    gint64 total = g_get_monotonic_time() - start;
    printf("PASS: complete %d-child indexed traversal, exact unique owner/path/order; %.1f ms total, %.1f us mean, %lld us max, %zu-byte max serialized GVariant reply body\n",
           CHILDREN, total/1000.0, (double)total/CHILDREN, (long long)max_us, max_body);
    /* Re-fetch selected original indexes, not a cache; no retained child list. */
    for (gint i = CHILDREN-1; i >= 0; i -= 50000) {
        GVariant *reply = call(bus, argv[1], ACC, "GetChildAtIndex", g_variant_new("(i)",i), G_VARIANT_TYPE("((so))"));
        if (!reply) return 6;
        const gchar *sender,*path;
        g_variant_get(reply,"((&s&o))",&sender,&path);
        gchar expected[128]; g_snprintf(expected,sizeof expected,ROOT "/child_%d",i);
        gboolean valid = !strcmp(sender,argv[1]) && !strcmp(path,expected);
        g_variant_unref(reply);
        if (!valid) return 7;
    }
    /* Persistent text reads avoid shell process overhead. Count exact scalar
     * coverage and hash independent expected bytes, with no whole-field copy. */
    GChecksum *actual=g_checksum_new(G_CHECKSUM_SHA256);
    GChecksum *expected=g_checksum_new(G_CHECKSUM_SHA256);
    const gunichar pattern[]={0x05d0,0x1f642,0x61,0x0301};
    gsize total_bytes=0, max_text_body=0;
    for (gint i=0;i<600000;i+=1024) {
        gint end=MIN(i+1024,600000);
        GVariant *reply=call(bus,argv[1],TEXT,"GetText",g_variant_new("(ii)",i,end),G_VARIANT_TYPE("(s)"));
        if (!reply) return 8;
        const gchar *text; g_variant_get(reply,"(&s)",&text);
        gsize len=strlen(text);
        gsize body=g_variant_get_size(reply);
        if (body>max_text_body) max_text_body=body;
        if (len>4096 || !g_utf8_validate(text,len,NULL) || g_utf8_strlen(text,len)!=end-i) return 9;
        g_checksum_update(actual,(const guchar*)text,len);
        total_bytes+=len;
        for (gint j=i;j<end;++j) {
            gchar bytes[6]; gint n=g_unichar_to_utf8(pattern[j%4],bytes);
            g_checksum_update(expected,(const guchar*)bytes,n);
        }
        g_variant_unref(reply);
    }
    gboolean valid=total_bytes==1350000 && !strcmp(g_checksum_get_string(actual),g_checksum_get_string(expected));
    g_checksum_free(actual); g_checksum_free(expected);
    g_object_unref(bus);
    if (!valid) return 10;
    printf("PASS: persistent native text traversal 600000 scalars / %zu UTF-8 bytes, independent hash, %zu-byte maximum serialized reply body\n",total_bytes,max_text_body);
    return 0;
}

