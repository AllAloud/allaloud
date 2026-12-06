/* Independent WebKitGTK accessibility fixture; no network resources. */
#include <gtk/gtk.h>
#include <webkit2/webkit2.h>
int main(int argc, char **argv) {
    gtk_init(&argc, &argv);
    GtkWidget *window = gtk_window_new(GTK_WINDOW_TOPLEVEL);
    gtk_window_set_title(GTK_WINDOW(window), "AllAloud DOC-P01 WebKit fixture");
    GtkWidget *view = webkit_web_view_new();
    gtk_container_add(GTK_CONTAINER(window), view);
    GString *html = g_string_new("<!doctype html><html><head><title>Fixture</title></head><body>");
    for (int i = 0; i < 3; ++i)
        g_string_append_printf(html, "<h2>Heading %d</h2><p>\327\220\360\237\231\202a\314\201</p><a href='#end'>Link %d</a>", i, i);
    g_string_append(html, "<p id='end'>End</p></body></html>");
    webkit_web_view_load_html(WEBKIT_WEB_VIEW(view), html->str, NULL);
    g_string_free(html, TRUE);
    gtk_window_set_default_size(GTK_WINDOW(window), 400, 300);
    gtk_widget_show_all(window);
    gtk_widget_grab_focus(view);
    gtk_main();
    return 0;
}
