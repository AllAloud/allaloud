# DOC-P01 — Linux bounded native acquisition checkpoint

Binding contract: 4366c9f0c33423074961c8d6c831540131ab0634,
`docs/allaloud/architecture/bounded-document-publication.md`; tracking #3.
This is a native D-Bus protocol fixture, not a new transport or shared ABI.

## Inherited acquisition audit

- `xa11y-linux/src/atspi.rs::get_atspi_children` calls GetChildren and
  deserializes the full child array before any node-count limit.
- `read_tree_parallel` and `read_tree` construct recursive trees. Their
  node limits do not bound payload sizes, depth, native reply or conversion
  allocations; parallel traversal may also enter work at zero remaining.
- `read_node` acquires complete names, attributes, relations and text.
  `get_text_content` asks for all CharacterCount characters in one call.
- Linux `events.rs::read_page_until` has a legacy PAGE_LIMIT of 20,000
  and builds a complete tree, ID vector and converted AOM before delivery.
  This is not DOC-P01 compliance. Do not change replay/legacy semantics
  or reuse that path as a qualified large-document fallback.
- `actions.rs::read_text` calls `atspi_text`, which requests GetText(0,-1).
  Focused text is independently unbounded. No production timing for
  retained allocation, depth or focus text is claimed by this inspection.

## Acquisition capabilities and required seam

Installed AT-SPI headers declare child-count/index access and character
count/text access. `ChildCount`, `GetChildAtIndex`, `CharacterCount`,
`GetText(start,end)` are candidate bounded operations, subject to provider
support. Count/offset and a D-Bus path do not prove a coherent revision.
Require D0-approved xa11y seam: connection/bus lifetime and sender identity,
content-free classification, scalar child count/index, bounded text range,
original capture/authority ticket, change/retirement notices, bounded
method deadline and native reply allocation accounting. No bulk GetChildren,
GetText(0,-1), full-tree read or eager property cache in new path. A provider
that cannot honor bounded requests or revision evidence remains unsupported
or explicitly partial. Unbounded Name/attributes/relations need separate
capability assessment; do not silently omit or truncate them.

Shared consumer-issued credits and transaction identity will come from
W3-WEB/D0. No independent native document queue, staging buffer or cursor
ABI is introduced by this fixture. W3-TEXT owns common offset interpretation.

## Executable fixture

Run `bash crates/okur-linux/tests/doc-p01/check-ranges.sh` with GCC,
GIO development headers, Python 3, gdbus and dbus-run-session. It compiles
an independent AT-SPI-shaped D-Bus peer, creates private temporary runtime
and cache directories, removes desktop/session/AT-SPI variables and uses
a disposable bus. No actual desktop application is touched. It exposes
100,001 logical child references and 600,000 Unicode scalar values
(1,350,000 logical UTF-8 bytes). It constructs a single child reference or
at most 1,024 scalars per requested range; sample UTF-8 bound is 4,096 bytes.
The client independently checks exact start/middle/end indexes and text,
combining and RTL characters, empty end range, invalid child and oversized
text errors. It never creates the full logical text or logs its contents.

Observed aiserver: pass, 35.4 ms for sample operations including gdbus
process startup; not native provider latency percentiles or RSS. Bus
inotify warning observed. The peer is not registered with the accessibility
registry and does not implement actual accessible child objects. The samples
are not full traversal, eviction, revision-pinned refetch, cancellation,
provider failure, retained-memory or application-effect qualification.
Real GTK/Qt/browser compatibility and all DOC-P01 gates remain OPEN.
