"""Minimal Google Play Developer API client (Python 3.9+).

Dependencies: ``google-auth`` and ``requests`` (``pip install google-auth requests``).

- Authenticates as a service account through ``google.oauth2.service_account``
  (Google Cloud Console > IAM & Admin > Service Accounts; the account also
  needs permissions in Play Console > Users and permissions). The library
  mints and refreshes the OAuth2 access token.
- Responses come back as plain dicts/lists; Google's ``error`` object becomes
  :class:`GPLAYError`.

Snippets pass absolute URLs because Google spreads the Play APIs over several
hosts (androidpublisher, playdeveloperreporting, playgameservices,
playintegrity, playcustomapp).

Configure via environment (GOOGLE_PLAY_SERVICE_ACCOUNT_FILE, GOOGLE_PLAY_SCOPES).
"""

from __future__ import annotations

import os
import threading
from typing import Any, Optional, Union

import requests
from google.auth.transport.requests import Request
from google.oauth2 import service_account

BASE_SCOPES = [
    "https://www.googleapis.com/auth/androidpublisher",
    "https://www.googleapis.com/auth/playdeveloperreporting",
]
Query = dict[str, Union[str, list[str], None]]


class GPLAYError(Exception):
    """A non-2xx answer from a Google API."""

    def __init__(self, status: int, message: str, reason: str = ""):
        super().__init__(f"HTTP {status} {reason}: {message}")
        self.status = status
        self.message = message
        self.reason = reason


class _Client:
    def __init__(self) -> None:
        self._lock = threading.Lock()
        self._creds: Optional[service_account.Credentials] = None

    def _credentials(self) -> service_account.Credentials:
        with self._lock:
            if self._creds is None:
                path = os.environ.get("GOOGLE_PLAY_SERVICE_ACCOUNT_FILE")
                if not path:
                    raise RuntimeError("set GOOGLE_PLAY_SERVICE_ACCOUNT_FILE")
                scopes = os.environ.get("GOOGLE_PLAY_SCOPES", " ".join(BASE_SCOPES)).split()
                self._creds = service_account.Credentials.from_service_account_file(path, scopes=scopes)
            return self._creds

    def token(self) -> str:
        creds = self._credentials()
        if not creds.valid:
            creds.refresh(Request())
        return creds.token or ""

    def send(
        self,
        method: str,
        url: str,
        query: Optional[Query] = None,
        body: Any = None,
    ) -> tuple[int, Any]:
        params = {k: v for k, v in (query or {}).items() if v is not None}
        resp = requests.request(
            method,
            url,
            params=params,
            json=body if body is not None else None,
            headers={"Authorization": f"Bearer {self.token()}"},
            timeout=60,
        )
        try:
            data = resp.json()
        except ValueError:
            data = None
        if not 200 <= resp.status_code < 300:
            err = (data or {}).get("error", {}) if isinstance(data, dict) else {}
            raise GPLAYError(resp.status_code, err.get("message", resp.text[:200]), err.get("status", ""))
        return resp.status_code, data

    def get(self, url: str, query: Optional[Query] = None) -> tuple[int, Any]:
        return self.send("GET", url, query)

    def post(self, url: str, body: Any = None, query: Optional[Query] = None) -> tuple[int, Any]:
        return self.send("POST", url, query, body)

    def patch(self, url: str, body: Any, query: Optional[Query] = None) -> tuple[int, Any]:
        return self.send("PATCH", url, query, body)

    def delete(self, url: str, query: Optional[Query] = None) -> tuple[int, Any]:
        return self.send("DELETE", url, query)


gplay = _Client()
