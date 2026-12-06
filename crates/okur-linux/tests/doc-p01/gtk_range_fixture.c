/* Synthetic application using real GTK3 accessibility implementation. */
#include <gtk/gtk.h>
#include <gdk/gdkx.h>
#include <atk/atk.h>
#include <glib-unix.h>
#include <signal.h>

static gboolean mutation_idle(gpointer data) {
    (void)data;
    const gchar *path = g_getenv("ALLALOUD_FIXTURE_IDLE_JOURNAL");
    if (path) g_file_set_contents(path, "idle\n", -1, NULL);
    return G_SOURCE_REMOVE;
}

static gboolean mutate(gpointer data) {
    GtkTextBuffer *buffer = GTK_TEXT_BUFFER(data);
    GtkTextIter begin, end;
    gtk_text_buffer_get_iter_at_offset(buffer, &begin, 2);
    gtk_text_buffer_get_iter_at_offset(buffer, &end, 3);
    gtk_text_buffer_delete(buffer, &begin, &end);
    gtk_text_buffer_insert(buffer, &begin, "b", 1);
    const gchar *journal = g_getenv("ALLALOUD_FIXTURE_JOURNAL");
    if (!journal || !g_file_set_contents(journal, "2\n", -1, NULL))
        g_error("could not record fixture mutation");
    g_idle_add(mutation_idle, NULL);
    return G_SOURCE_REMOVE;
}

static void fixture_clicked(GtkButton *button, gpointer data) {
    (void)data;
    const gchar *journal = g_getenv("ALLALOUD_FIXTURE_ACTION_JOURNAL");
    if (!journal || !g_file_set_contents(journal, "1\n", -1, NULL))
        g_error("could not record fixture action");
    gtk_widget_set_sensitive(GTK_WIDGET(button), FALSE);
}

typedef struct {
    GtkWidget *windows[2];
    GtkWidget *fields[2];
    guint current;
} FocusFixture;

static gboolean switch_fixture_focus(gpointer data) {
    FocusFixture *fixture = data;
    fixture->current = 1 - fixture->current;
    GtkWidget *window = fixture->windows[fixture->current];
    gtk_widget_grab_focus(fixture->fields[fixture->current]);
    gtk_window_present(GTK_WINDOW(window));
    GdkWindow *native = gtk_widget_get_window(window);
    gdk_window_focus(native, GDK_CURRENT_TIME);
    return G_SOURCE_CONTINUE;
}

static void run_focus_fixture(void) {
    FocusFixture fixture = { .current = 1 };
    for (guint i = 0; i < 2; ++i) {
        fixture.windows[i] = gtk_window_new(GTK_WINDOW_TOPLEVEL);
        gtk_window_set_title(GTK_WINDOW(fixture.windows[i]),
            i ? "Fixture protected window" : "Fixture ordinary window");
        gtk_window_set_default_size(GTK_WINDOW(fixture.windows[i]), 320, 100);
        fixture.fields[i] = gtk_entry_new();
        if (i) gtk_entry_set_visibility(GTK_ENTRY(fixture.fields[i]), FALSE);
        gtk_entry_set_text(GTK_ENTRY(fixture.fields[i]), "fixture-only");
        gtk_container_add(GTK_CONTAINER(fixture.windows[i]), fixture.fields[i]);
        gtk_widget_show_all(fixture.windows[i]);
    }
    const gchar *journal = g_getenv("ALLALOUD_FIXTURE_FOCUS_JOURNAL");
    gchar *ids = g_strdup_printf("%lu %lu\n",
        (unsigned long)gdk_x11_window_get_xid(gtk_widget_get_window(fixture.windows[0])),
        (unsigned long)gdk_x11_window_get_xid(gtk_widget_get_window(fixture.windows[1])));
    if (!journal || !g_file_set_contents(journal, ids, -1, NULL))
        g_error("could not record fixture window identities");
    g_free(ids);
    g_unix_signal_add(SIGUSR2, switch_fixture_focus, &fixture);
    switch_fixture_focus(&fixture);
    gtk_main();
}

int main(int argc, char **argv) {
    gtk_init(&argc, &argv);
    if (g_getenv("ALLALOUD_FIXTURE_FOCUS")) { run_focus_fixture(); return 0; }
    GtkWidget *window = gtk_window_new(GTK_WINDOW_TOPLEVEL);
    gtk_window_set_title(GTK_WINDOW(window), "AllAloud DOC-P01 GTK fixture");
    GtkWidget *box = gtk_box_new(GTK_ORIENTATION_VERTICAL, 0);
    gtk_container_add(GTK_CONTAINER(window), box);
    GtkWidget *text = gtk_text_view_new();
    if (g_getenv("ALLALOUD_FIXTURE_WRAP_CHAR"))
        gtk_text_view_set_wrap_mode(GTK_TEXT_VIEW(text), GTK_WRAP_CHAR);
    atk_object_set_name(gtk_widget_get_accessible(text), "Fixture ordinary text");
    /* Generate content only inside the independent application provider. */
    GString *contents = g_string_sized_new(1350000);
    gboolean paragraphs = g_getenv("ALLALOUD_FIXTURE_PARAGRAPHS") != NULL;
    const gchar *extent = g_getenv("ALLALOUD_FIXTURE_SCALARS");
    guint64 scalars = extent ? g_ascii_strtoull(extent, NULL, 10) : 600000;
    if (scalars < 4096 || scalars > 600000 || scalars % 4 != 0)
        g_error("unsupported fixture extent");
    for (guint64 i = 0; i < scalars / 4; ++i) {
        if (paragraphs && i % 64 == 63)
            g_string_append(contents, "\327\220\360\237\231\202a\n");
        else
            g_string_append(contents, "\327\220\360\237\231\202a\314\201");
    }
    gtk_text_buffer_set_text(gtk_text_view_get_buffer(GTK_TEXT_VIEW(text)), contents->str, -1);
    g_string_free(contents, TRUE);
    GtkWidget *scroll = gtk_scrolled_window_new(NULL,NULL);
    gtk_container_add(GTK_CONTAINER(scroll), text);
    gtk_box_pack_start(GTK_BOX(box), scroll, TRUE, TRUE, 0);
    GtkWidget *small = gtk_text_view_new();
    atk_object_set_name(gtk_widget_get_accessible(small), "Fixture short ordinary text");
    gtk_text_buffer_set_text(gtk_text_view_get_buffer(GTK_TEXT_VIEW(small)),
        "\327\220\360\237\231\202a\314\201", -1);
    gtk_widget_set_size_request(small, 100, 32);
    gtk_box_pack_start(GTK_BOX(box), small, FALSE, FALSE, 0);
    GtkWidget *password = gtk_entry_new();
    gtk_entry_set_visibility(GTK_ENTRY(password), FALSE);
    gtk_entry_set_text(GTK_ENTRY(password), "fixture-only");
    atk_object_set_name(gtk_widget_get_accessible(password), "Fixture protected entry");
    gtk_box_pack_start(GTK_BOX(box), password, FALSE, FALSE, 0);
    if (g_getenv("ALLALOUD_FIXTURE_ACTION")) {
        GtkWidget *button = gtk_button_new_with_label("Fixture one-shot button");
        g_signal_connect(button, "clicked", G_CALLBACK(fixture_clicked), NULL);
        gtk_box_pack_start(GTK_BOX(box), button, FALSE, FALSE, 0);
    }
    gtk_window_set_default_size(GTK_WINDOW(window), 400, 300);
    g_unix_signal_add(SIGUSR1, mutate, gtk_text_view_get_buffer(GTK_TEXT_VIEW(
        g_getenv("ALLALOUD_FIXTURE_MUTATE_LARGE") ? text : small)));
    gtk_widget_show_all(window);
    gtk_main();
    return 0;
}
