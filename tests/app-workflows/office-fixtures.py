"""Generate independently authored, macro-free ODF application test inputs.

Only creates new files in an explicitly supplied disposable directory.
These are ODF documents, not evidence of native Microsoft Office compatibility.
"""
from pathlib import Path
from zipfile import ZipFile, ZipInfo, ZIP_STORED, ZIP_DEFLATED
import argparse
from xml.sax.saxutils import escape

NS = (
    'xmlns:office="urn:oasis:names:tc:opendocument:xmlns:office:1.0" '
    'xmlns:text="urn:oasis:names:tc:opendocument:xmlns:text:1.0" '
    'xmlns:table="urn:oasis:names:tc:opendocument:xmlns:table:1.0" '
    'xmlns:style="urn:oasis:names:tc:opendocument:xmlns:style:1.0" '
    'xmlns:draw="urn:oasis:names:tc:opendocument:xmlns:drawing:1.0" '
    'xmlns:presentation="urn:oasis:names:tc:opendocument:xmlns:presentation:1.0" '
    'xmlns:svg="urn:oasis:names:tc:opendocument:xmlns:svg-compatible:1.0" '
    'xmlns:fo="urn:oasis:names:tc:opendocument:xmlns:xsl-fo-compatible:1.0" '
    'xmlns:dc="http://purl.org/dc/elements/1.1/" '
    'xmlns:of="urn:oasis:names:tc:opendocument:xmlns:of:1.2"'
)
DOCUMENT = '''<office:text><text:tracked-changes><text:changed-region text:id="change1"><text:insertion><office:change-info><dc:creator>Fixture</dc:creator><dc:date>2000-01-01T00:00:00Z</dc:date></office:change-info></text:insertion></text:changed-region></text:tracked-changes><text:h text:outline-level="1">Orchard report</text:h><text:p>Original paragraph. <text:change-start text:change-id="change1"/>Revised sentence.<text:change-end text:change-id="change1"/></text:p><text:p><office:annotation><dc:creator>Fixture</dc:creator><text:p>Check this paragraph.</text:p></office:annotation>Intentional misspeling.</text:p></office:text>'''
CELL_STYLES = '''<style:style style:name="editable" style:family="table-cell"><style:table-cell-properties style:cell-protect="none"/></style:style><style:style style:name="locked" style:family="table-cell"><style:table-cell-properties style:cell-protect="protected"/></style:style>'''
SHEET = '''<office:spreadsheet><table:content-validations><table:content-validation table:name="whole" table:condition="of:cell-content-is-whole-number()" table:allow-empty-cell="false" table:base-cell-address="Inventory.B2"/></table:content-validations><table:table table:name="Inventory" table:protected="true"><table:table-column table:number-columns-repeated="3"/><table:table-row><table:table-cell table:number-columns-spanned="2" office:value-type="string"><text:p>Inventory header</text:p></table:table-cell><table:covered-table-cell/><table:table-cell office:value-type="string"><text:p>Protected</text:p></table:table-cell></table:table-row><table:table-row><table:table-cell office:value-type="string"><text:p>Pear</text:p></table:table-cell><table:table-cell table:style-name="editable" table:content-validation-name="whole" table:formula="of:=2+3" office:value-type="float" office:value="5"><text:p>5</text:p></table:table-cell><table:table-cell table:style-name="locked" office:value-type="float" office:value="9"><text:p>9</text:p></table:table-cell></table:table-row></table:table></office:spreadsheet>'''
PRESENTATION_STYLES = '''<style:style style:name="page" style:family="drawing-page"/><style:style style:name="title" style:family="presentation"><style:text-properties fo:font-size="32pt"/></style:style>'''
MASTER_STYLES = '''<office:automatic-styles><style:page-layout style:name="layout"><style:page-layout-properties fo:page-width="28cm" fo:page-height="21cm" style:print-orientation="landscape"/></style:page-layout></office:automatic-styles><office:master-styles><style:master-page style:name="master" style:page-layout-name="layout"/></office:master-styles>'''


def slide(title, notes):
    return (
        f'<draw:page draw:name="{escape(title)}" draw:style-name="page" draw:master-page-name="master">'
        '<draw:frame presentation:class="title" presentation:style-name="title" '
        'svg:x="2cm" svg:y="2cm" svg:width="24cm" svg:height="3cm">'
        f'<draw:text-box><text:p>{escape(title)}</text:p></draw:text-box></draw:frame>'
        '<presentation:notes><draw:frame presentation:class="notes" '
        'svg:x="2cm" svg:y="6cm" svg:width="24cm" svg:height="4cm">'
        f'<draw:text-box><text:p>{escape(notes)}</text:p></draw:text-box></draw:frame>'
        '</presentation:notes></draw:page>'
    )


def write_package(path, subtype, body, automatic="", master=""):
    mime = f"application/vnd.oasis.opendocument.{subtype}"
    content = (
        f'<?xml version="1.0" encoding="UTF-8"?><office:document-content {NS} office:version="1.3">'
        f'<office:automatic-styles>{automatic}</office:automatic-styles><office:body>{body}</office:body>'
        '</office:document-content>'
    )
    styles = (
        f'<?xml version="1.0" encoding="UTF-8"?><office:document-styles {NS} office:version="1.3">'
        f'<office:styles/>{master}</office:document-styles>'
    )
    manifest = (
        '<?xml version="1.0" encoding="UTF-8"?>'
        '<manifest:manifest xmlns:manifest="urn:oasis:names:tc:opendocument:xmlns:manifest:1.0" manifest:version="1.3">'
        f'<manifest:file-entry manifest:full-path="/" manifest:media-type="{mime}" manifest:version="1.3"/>'
        '<manifest:file-entry manifest:full-path="content.xml" manifest:media-type="text/xml"/>'
        '<manifest:file-entry manifest:full-path="styles.xml" manifest:media-type="text/xml"/>'
        '</manifest:manifest>'
    )
    with ZipFile(path, "x") as archive:
        for name, value in (("mimetype", mime), ("content.xml", content), ("styles.xml", styles),
                            ("META-INF/manifest.xml", manifest)):
            info = ZipInfo(name, date_time=(2000, 1, 1, 0, 0, 0))
            info.compress_type = ZIP_STORED if name == "mimetype" else ZIP_DEFLATED
            archive.writestr(info, value.encode("utf-8"))


def generate(directory):
    directory = Path(directory)
    directory.mkdir(parents=True, exist_ok=True)
    paths = [directory / name for name in ("orchard.odt", "inventory.ods", "slides.odp")]
    if any(p.exists() for p in paths):
        raise FileExistsError("Use a new disposable directory; no existing file is overwritten")
    write_package(paths[0], "text", DOCUMENT)
    write_package(paths[1], "spreadsheet", SHEET, CELL_STYLES)
    body = "<office:presentation>" + slide("Alpha slide", "Alpha notes") + slide("Beta slide", "Beta notes") + "</office:presentation>"
    write_package(paths[2], "presentation", body, PRESENTATION_STYLES, MASTER_STYLES)
    return paths


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("directory")
    args = parser.parse_args()
    for path in generate(args.directory):
        print(path)
