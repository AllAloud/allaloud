# GTK3 long unbroken text mutation: upstream report draft

Scope: a disposable GTK3 application and its actual AT-SPI provider.
No real document or protected content. No AllAloud production patch.

## Reproduction
On an isolated Linux desktop with GTK3 development headers, GLib/GIO,
AT-SPI2, Xvnc, Xauth, X11 utilities, Python and a compiler, use:
`bash crates/okur-linux/tests/doc-p01/check-gtk-ranges.sh gtk-large-mutation`.
The runner creates its own authenticated X server and private bus,
builds and starts only the fixture, selects its original provider,
reads numeric role before content, and verifies sampled Unicode ranges.
The fixture generates 600000 Unicode scalars in a single line, then
changes one scalar without changing extent and journals mutation commit.
The next CharacterCount call requests the unchanged 2s gdbus timeout.
The provider's idle callback is independently journaled.

## Observed failure and controls
On aiserver GTK 3.24.49 / Pango library 1.56.3, the 600000-scalar
single line consistently failed after mutation, with no main-loop idle.
Prior failed-call wall 3.677s / own provider CPU 3.670s; incomplete
symbol-only unwind after failed call included pango_renderer_set_alpha,
pango_renderer_draw_layout_line, gtk_text_layout_draw,
gtk_container_propagate_draw. Latest reproduced 3.647s / 3.640s CPU.
Observed wall exceeds requested gdbus timeout; not a 2s guarantee.
25000 and 100000 scalar single-line controls passed. A 600000-scalar
paragraph-separated control passed, but changes document layout.
Same-content GTK_WRAP_CHAR control failed 4.512s / 4.500s CPU.
Original failure is retained. No claim of precise internal cause,
upstream correction or provider remote drain. AllAloud's independent
scalar owner locally retires without redispatch in measured 1.001s.
Suggested upstream investigation: GTK/Pango layout/drawing after
same-length mutation of a very long logical line; responsiveness of
AT-SPI main loop while rendering. No filing or third-party change made.
