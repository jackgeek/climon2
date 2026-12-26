import json
import unittest
from html.parser import HTMLParser
from pathlib import Path
from urllib.parse import urlsplit


SITE = Path(__file__).resolve().parents[1] / "site"


class Page(HTMLParser):
    def __init__(self, source):
        super().__init__()
        self.resources = []
        self.images = []
        self.text = []
        self.feed(source)

    def handle_starttag(self, tag, attrs):
        attrs = dict(attrs)
        for name in ("src", "href"):
            if name in attrs:
                self.resources.append(attrs[name])
        if tag == "img":
            self.images.append(attrs)

    def handle_data(self, data):
        self.text.append(data)


class PagesTest(unittest.TestCase):
    def test_placeholder_and_accessible_logo(self):
        page = Page((SITE / "index.html").read_text())
        self.assertIn("COMING SOON", "".join(page.text))
        self.assertTrue(page.images)
        for image in page.images:
            self.assertTrue(image.get("alt"))

    def test_every_local_resource_is_published(self):
        pages = list(SITE.rglob("*.html"))
        self.assertTrue(pages)
        for path in pages:
            for resource in Page(path.read_text()).resources:
                url = urlsplit(resource)
                if url.scheme or url.netloc or not url.path:
                    continue
                target = (
                    SITE / url.path.lstrip("/")
                    if url.path.startswith("/")
                    else path.parent / url.path
                )
                if not target.suffix and not target.is_file():
                    target = target.with_suffix(".html")
                with self.subTest(page=path.name, resource=resource):
                    self.assertTrue(target.is_file(), str(target))
                    self.assertGreater(target.stat().st_size, 0)

    def test_existing_public_routes_and_domain_are_preserved(self):
        for name in ("privacystatement.html", "termsofservice.html"):
            with self.subTest(route=name):
                self.assertIn("<html", (SITE / name).read_text().lower())
        association = json.loads(
            (SITE / ".well-known/microsoft-identity-association.json").read_text()
        )
        self.assertTrue(association["associatedApplications"])
        self.assertEqual((SITE / "CNAME").read_text().strip(), "climon.org")


if __name__ == "__main__":
    unittest.main()
