#!/usr/bin/env python3
"""Create an ignored local environment with fresh database credentials.

Existing configuration is never overwritten or printed. This does not start
services or rotate credentials in an existing PostgreSQL volume.
"""
from __future__ import annotations

import os
from pathlib import Path
import secrets
import sys
from urllib.parse import quote, urlunsplit


def database_url(password: str, *, user="explorer", database="explorer", host="postgres:5432") -> str:
    authority = f"{quote(user, safe='')}:{quote(password, safe='')}@{host}"
    return urlunsplit(("postgres", authority, "/" + quote(database, safe=""), "", ""))


def configure(path: Path, template: Path) -> None:
    password = secrets.token_urlsafe(24)
    replacements = {"POSTGRES_PASSWORD": password, "DATABASE_URL": database_url(password)}
    source = template.read_text()
    lines = [key + "=" + replacements[key] if (key := line.split("=", 1)[0]) in replacements else line
             for line in source.splitlines()]
    if not all(any(line.startswith(key + "=") for line in lines) for key in replacements):
        raise ValueError("environment template lacks database settings")
    # O_EXCL protects existing user settings; 0600 protects the newly generated secret.
    fd = os.open(path, os.O_WRONLY | os.O_CREAT | os.O_EXCL, 0o600)
    with os.fdopen(fd, "w") as output:
        output.write("\n".join(lines) + "\n")


def main():
    root = Path(__file__).resolve().parent.parent
    try:
        configure(root / ".env", root / ".env.example")
    except FileExistsError:
        print("Existing .env preserved. Add DATABASE_URL using its existing database credentials if needed.")
        return 1
    print("Created private local .env configuration. No services were started.")
    return 0


if __name__ == "__main__":
    sys.exit(main())
