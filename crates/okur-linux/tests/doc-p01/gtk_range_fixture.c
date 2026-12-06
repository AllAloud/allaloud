/* Synthetic application using real GTK3 accessibility implementation. */
#include <gtk/gtk.h>
#include <atk/atk.h>

int main(int argc, char **argv) {
    gtk_init(&argc, &argv);
    GtkWidget *window = gtk_window_new(GTK_WINDOW_TOPLEVEL);
    gtk_window_set_title(GTK_WINDOW(window), "AllAloud DOC-P01 GTK fixture");
    GtkWidget *box = gtk_box_new(GTK_ORIENTATION_VERTICAL, 0);
    gtk_container_add(GTK_CONTAINER(window), box);
    GtkWidget *text = gtk_text_view_new();
    atk_object_set_name(gtk_widget_get_accessible(text), "Fixture ordinary text");
    /* Generate content only inside the independent application provider. */
    GString *contents = g_string_sized_new(1350000);
    for (int i = 0; i < 150000; ++i)
        g_string_append(contents, "\327\220\360\237\231\202a\314\201");
    gtk_text_buffer_set_text(gtk_text_view_get_buffer(GTK_TEXT_VIEW(text)), contents->str, -1);
    g_string_free(contents, TRUE);
    GtkWidget *scroll = gtk_scrolled_window_new(NULL,NULL);
    gtk_container_add(GTK_CONTAINER(scroll), text);
    gtk_box_pack_start(GTK_BOX(box), scroll, TRUE, TRUE, 0);
    GtkWidget *password = gtk_entry_new();
    gtk_entry_set_visibility(GTK_ENTRY(password), FALSE);
    gtk_entry_set_text(GTK_ENTRY(password), "fixture-only");
    atk_object_set_name(gtk_widget_get_accessible(password), "Fixture protected entry");
    gtk_box_pack_start(GTK_BOX(box), password, FALSE, FALSE, 0);
    gtk_window_set_default_size(GTK_WINDOW(window), 400, 300);
    gtk_widget_show_all(window);
    gtk_main();
    return 0;
}
