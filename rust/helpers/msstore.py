"""Minimal Microsoft Store submission API client (Python 3.9+).

Dependencies: ``requests`` (``pip install requests``).

- Authenticates with the Azure AD client-credential flow
  (``POST https://login.microsoftonline.com/{tenant}/oauth2/token``) and
  caches the access token until 5 minutes before it expires. The Azure AD
  application must be associated with the Partner Center account
  (Account settings > User management > Add Azure AD application).
- Responses come back as plain dicts/lists; a non-2xx answer becomes
  :class:`MSSTOREError`.

Snippets pass absolute URLs: the submission API lives under
https://manage.devcenter.microsoft.com/v1.0/my.

Configure via environment (MICROSOFT_STORE_TENANT_ID, MICROSOFT_STORE_CLIENT_ID,
MICROSOFT_STORE_CLIENT_SECRET, optional MSSTORE_AUTH_BASE).
"""

from __future__ import annotations

import os
import threading
import time
from typing import Any, Optional, Union

import requests

Query = dict[str, Union[str, list[str], None]]


class MSSTOREError(Exception):
    """A non-2xx answer from the Microsoft Store submission API."""

    def __init__(self, status: int, code: str, message: str):
        super().__init__(f"HTTP {status} {code}: {message}")
        self.status = status
        self.code = code
        self.message = message


class _Client:
    def __init__(self) -> None:
        self._lock = threading.Lock()
        self._token: Optional[str] = None
        self._expires_at = 0.0

    def _token_request(self) -> str:
        form = {
            "grant_type": "client_credentials",
            "client_id": os.environ.get("MICROSOFT_STORE_CLIENT_ID", "<CLIENT_ID>"),
            "client_secret": os.environ.get("MICROSOFT_STORE_CLIENT_SECRET", "<CLIENT_SECRET>"),
            "resource": "https://manage.devcenter.microsoft.com",
        }
        authority = os.environ.get("MSSTORE_AUTH_BASE", "https://login.microsoftonline.com").rstrip("/")
        tenant = os.environ.get("MICROSOFT_STORE_TENANT_ID", "<TENANT_ID>")
        resp = requests.post(
            f"{authority}/{tenant}/oauth2/token",
            data=form,
            headers={"Accept": "application/json"},
            timeout=60,
        )
        try:
            data = resp.json()
        except ValueError:
            data = None
        token = (data or {}).get("access_token") if isinstance(data, dict) else None
        if not resp.ok or not token:
            description = (data or {}).get("error_description") or (data or {}).get("error") if isinstance(data, dict) else None
            raise MSSTOREError(resp.status_code, "AUTH", description or resp.text[:200])
        return token

    def token(self) -> str:
        with self._lock:
            if self._token and time.time() < self._expires_at:
                return self._token
            self._token = self._token_request()
            # Minted again 5 minutes before the hour is over.
            self._expires_at = time.time() + 55 * 60
            return self._token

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
            headers={"Authorization": f"Bearer {self.token()}", "Accept": "application/json"},
            timeout=60,
        )
        try:
            data = resp.json()
        except ValueError:
            data = None
        if not 200 <= resp.status_code < 300:
            errors = (data or {}).get("errors") if isinstance(data, dict) else None
            first = errors[0] if isinstance(errors, list) and errors else {}
            code = str((data or {}).get("code") or first.get("code") or "")
            message = str((data or {}).get("message") or first.get("message") or resp.text[:200])
            raise MSSTOREError(resp.status_code, code, message)
        return resp.status_code, data

    def get(self, url: str, query: Optional[Query] = None) -> tuple[int, Any]:
        return self.send("GET", url, query)

    def post(self, url: str, body: Any = None, query: Optional[Query] = None) -> tuple[int, Any]:
        return self.send("POST", url, query, body)

    def patch(self, url: str, body: Any, query: Optional[Query] = None) -> tuple[int, Any]:
        return self.send("PATCH", url, query, body)

    def delete(self, url: str, query: Optional[Query] = None) -> tuple[int, Any]:
        return self.send("DELETE", url, query)

    def upload(self, url: str, data: bytes) -> tuple[int, Any]:
        """PUT raw bytes to an Azure Blob SAS URL: the submission ZIP to the ``fileUploadUrl`` of a submission. No Store token."""
        resp = requests.put(
            url,
            data=data,
            headers={"x-ms-blob-type": "BlockBlob", "Content-Type": "application/zip"},
            timeout=300,
        )
        try:
            parsed = resp.json()
        except ValueError:
            parsed = None
        if not 200 <= resp.status_code < 300:
            raise MSSTOREError(resp.status_code, "UPLOAD", resp.text[:200])
        return resp.status_code, parsed


msstore = _Client()
