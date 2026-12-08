import os
from pathlib import Path
import secrets
import tempfile
import unittest
from urllib.parse import urlsplit, unquote

from configure_local import configure, database_url


class LocalConfigurationTests(unittest.TestCase):
    def test_new_configuration_has_unique_matching_private_credentials(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            template = root / "example"
            template.write_text("POSTGRES_USER=explorer\nPOSTGRES_PASSWORD=\nDATABASE_URL=\n")
            passwords = []
            for name in ("first", "second"):
                path = root / name
                configure(path, template)
                settings = dict(line.split("=", 1) for line in path.read_text().splitlines())
                password = settings["POSTGRES_PASSWORD"]
                passwords.append(password)
                self.assertGreaterEqual(len(password), 32)
                self.assertEqual(unquote(urlsplit(settings["DATABASE_URL"]).password), password)
                self.assertEqual(os.stat(path).st_mode & 0o777, 0o600)
            self.assertNotEqual(passwords[0], passwords[1])

    def test_existing_user_configuration_is_not_overwritten(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            target, template = root / "settings", root / "example"
            target.write_text("existing-owner-configuration")
            template.write_text("POSTGRES_PASSWORD=\nDATABASE_URL=\n")
            with self.assertRaises(FileExistsError):
                configure(target, template)
            self.assertEqual(target.read_text(), "existing-owner-configuration")

    def test_connection_values_are_encoded_without_changing_password(self):
        password = secrets.token_urlsafe(24) + "@:/?"
        parsed = urlsplit(database_url(password))
        self.assertEqual(unquote(parsed.password), password)
        self.assertEqual(parsed.hostname, "postgres")


if __name__ == "__main__":
    unittest.main()
