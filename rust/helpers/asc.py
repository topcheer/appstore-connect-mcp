"""Minimal App Store Connect API client (Python 3.9+, asyncio).

Dependencies: ``httpx`` and ``PyJWT[cryptography]`` (``pip install httpx "PyJWT[cryptography]"``).

- Signs the ES256 JWT with your .p8 key (App Store Connect → Users and Access →
  Integrations → App Store Connect API) and caches it for ~19 minutes.
- Speaks JSON:API: responses come back as plain dicts/lists, Apple's ``errors[]``
  becomes :class:`ASCError`, :meth:`ASC.get_all` follows ``links.next``.

Configure via environment (APP_STORE_CONNECT_ISSUER_ID / _KEY_ID / _PRIVATE_KEY).
"""

from __future__ import annotations

import os
import time
from typing import Any, Callable, Optional, Union

import httpx
import jwt  # PyJWT

BASE = "https://api.appstoreconnect.apple.com"
Query = dict[str, Union[str, list[str]]]


class ASCError(Exception):
    def __init__(self, status: int, code: str, detail: str):
        super().__init__(f"ASC {status} {code}: {detail}")
        self.status, self.code, self.detail = status, code, detail


class ASC:
    def __init__(
        self,
        issuer_id: Optional[str] = None,
        key_id: Optional[str] = None,
        p8: Optional[str] = None,
        client: Optional[httpx.AsyncClient] = None,
    ) -> None:
        self.issuer_id = issuer_id or os.environ.get("APP_STORE_CONNECT_ISSUER_ID", "<ISSUER_ID>")
        self.key_id = key_id or os.environ.get("APP_STORE_CONNECT_KEY_ID", "<KEY_ID>")
        p8 = p8 or os.environ.get("APP_STORE_CONNECT_PRIVATE_KEY") or "<PASTE YOUR .p8 KEY BODY HERE>"
        self.p8 = p8 if "BEGIN" in p8 else f"-----BEGIN PRIVATE KEY-----\n{p8}\n-----END PRIVATE KEY-----"
        self._client = client or httpx.AsyncClient(base_url=BASE, timeout=30)
        self._token: Optional[tuple[str, int]] = None

    def token(self) -> str:
        """ES256 JWT (``kid`` header, ``iss``/``iat``/``exp``/``aud`` claims), cached."""
        now = int(time.time())
        if self._token and self._token[1] > now + 60:
            return self._token[0]
        token = jwt.encode(
            {"iss": self.issuer_id, "iat": now, "exp": now + 20 * 60, "aud": "appstoreconnect-v1"},
            self.p8,
            algorithm="ES256",
            headers={"kid": self.key_id, "typ": "JWT"},
        )
        self._token = (token, now + 20 * 60)
        return token

    async def send(
        self,
        method: str,
        path: str,
        query: Optional[Query] = None,
        body: Optional[Any] = None,
    ) -> tuple[int, Any]:
        """One request. ``path`` may be a full ``links.next`` URL."""
        params = {k: (",".join(v) if isinstance(v, list) else v) for k, v in (query or {}).items()}
        headers = {"Authorization": f"Bearer {self.token()}", "Accept": "application/json"}
        content = None
        if body is not None:
            headers["Content-Type"] = "application/json"
            content = httpx.Request(method, path, json=body).content
        response = await self._client.request(method, path, params=params, headers=headers, content=content)
        data: Any = response.json() if response.content else None
        if not 200 <= response.status_code < 300:
            error = (data or {}).get("errors", [{}])[0] if isinstance(data, dict) else {}
            raise ASCError(response.status_code, error.get("code", "HTTP_ERROR"), error.get("detail", response.text))
        return response.status_code, data

    async def get(self, path: str, query: Optional[Query] = None) -> tuple[int, Any]:
        return await self.send("GET", path, query)

    async def post(self, path: str, body: Any, query: Optional[Query] = None) -> tuple[int, Any]:
        return await self.send("POST", path, query, body)

    async def patch(self, path: str, body: Any) -> tuple[int, Any]:
        return await self.send("PATCH", path, None, body)

    async def delete(self, path: str) -> tuple[int, Any]:
        return await self.send("DELETE", path)

    async def get_all(
        self,
        path: str,
        query: Optional[Query] = None,
        pluck: Callable[[list[Any]], list[Any]] = lambda data: data,
    ) -> list[Any]:
        """Follow JSON:API ``links.next``; ``pluck`` maps each page's ``data`` to what you want."""
        items: list[Any] = []
        next_path: Optional[str] = path
        page_query = query
        while next_path:
            _, data = await self.send("GET", next_path, page_query)
            page_query = None
            if not isinstance(data, dict):
                break
            items.extend(pluck(data.get("data") or []))
            next_path = (data.get("links") or {}).get("next")
        return items


asc = ASC()
