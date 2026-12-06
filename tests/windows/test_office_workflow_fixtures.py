"""Verify ODF inputs, not application rendering or native speech."""
from pathlib import Path
from zipfile import ZipFile, ZIP_STORED
from xml.etree import ElementTree as ET
import subprocess
import sys
import tempfile
import unittest

ROOT = Path(__file__).resolve().parents[1] / "app-workflows"
NS = {"office":"urn:oasis:names:tc:opendocument:xmlns:office:1.0",
      "text":"urn:oasis:names:tc:opendocument:xmlns:text:1.0",
      "table":"urn:oasis:names:tc:opendocument:xmlns:table:1.0",
      "draw":"urn:oasis:names:tc:opendocument:xmlns:drawing:1.0",
      "presentation":"urn:oasis:names:tc:opendocument:xmlns:presentation:1.0"}


class OfficeFixtures(unittest.TestCase):
    def test_independent_odf_inputs(self):
        with tempfile.TemporaryDirectory() as directory:
            command = [sys.executable, str(ROOT / "office-fixtures.py"), directory]
            subprocess.run(command, check=True, capture_output=True, timeout=5)
            contents = {}
            for filename, subtype in [("orchard.odt", "text"), ("inventory.ods", "spreadsheet"), ("slides.odp", "presentation")]:
                with ZipFile(Path(directory) / filename) as archive:
                    self.assertEqual(archive.infolist()[0].filename, "mimetype")
                    self.assertEqual(archive.infolist()[0].compress_type, ZIP_STORED)
                    self.assertEqual(archive.read("mimetype").decode(), "application/vnd.oasis.opendocument." + subtype)
                    self.assertIsNone(archive.testzip())
                    self.assertEqual(set(archive.namelist()), {"mimetype", "content.xml", "styles.xml", "META-INF/manifest.xml"})
                    for name in archive.namelist():
                        if name.endswith(".xml"):
                            ET.fromstring(archive.read(name))
                    contents[subtype] = ET.fromstring(archive.read("content.xml"))
            doc = contents["text"]
            self.assertEqual(doc.find(".//text:h", NS).text, "Orchard report")
            self.assertIsNotNone(doc.find(".//office:annotation", NS))
            self.assertIsNotNone(doc.find(".//text:changed-region", NS))
            sheet = contents["spreadsheet"]
            table = sheet.find(".//table:table", NS)
            self.assertEqual(table.get("{"+NS["table"]+"}protected"), "true")
            cells = table.findall("table:table-row", NS)[1].findall("table:table-cell", NS)
            self.assertEqual(cells[1].get("{"+NS["table"]+"}formula"), "of:=2+3")
            self.assertEqual(cells[2].get("{"+NS["office"]+"}value"), "9")
            slides = contents["presentation"].findall(".//draw:page", NS)
            self.assertEqual([s.get("{"+NS["draw"]+"}name") for s in slides], ["Alpha slide", "Beta slide"])
            self.assertTrue(all(s.find("presentation:notes", NS) is not None for s in slides))
            self.assertNotEqual(subprocess.run(command, capture_output=True, timeout=5).returncode, 0)


if __name__ == "__main__":
    unittest.main()
