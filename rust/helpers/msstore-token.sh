#!/usr/bin/env bash
# Mint an Azure AD access token for the Microsoft Store submission API
# (client-credential flow), using curl only.
#
#   MSSTORE_TOKEN=$(./msstore-token.sh)
#   curl ... -H "Authorization: Bearer $MSSTORE_TOKEN"
#
# Register the app in Microsoft Entra ID (App registrations) and associate it
# with the Partner Center account (Account settings > User management > Add
# Azure AD application). Tokens live about an hour.
set -euo pipefail

: "${MICROSOFT_STORE_TENANT_ID:?set MICROSOFT_STORE_TENANT_ID}"
: "${MICROSOFT_STORE_CLIENT_ID:?set MICROSOFT_STORE_CLIENT_ID}"
: "${MICROSOFT_STORE_CLIENT_SECRET:?set MICROSOFT_STORE_CLIENT_SECRET}"
AUTHORITY="${MSSTORE_AUTH_BASE:-https://login.microsoftonline.com}"

RESPONSE=$(curl -sS "$AUTHORITY/$MICROSOFT_STORE_TENANT_ID/oauth2/token" \
  -H "Accept: application/json" \
  --data-urlencode "grant_type=client_credentials" \
  --data-urlencode "client_id=$MICROSOFT_STORE_CLIENT_ID" \
  --data-urlencode "client_secret=$MICROSOFT_STORE_CLIENT_SECRET" \
  --data-urlencode "resource=https://manage.devcenter.microsoft.com")
# A JWT has no escaped quotes, so a text scan is enough to read the field.
TOKEN=$(printf '%s' "$RESPONSE" | sed -n 's/.*"access_token"[[:space:]]*:[[:space:]]*"\([^"]*\)".*/\1/p')
[[ -n "$TOKEN" ]] || { echo "no access token: $RESPONSE" >&2; exit 1; }
printf '%s\n' "$TOKEN"
