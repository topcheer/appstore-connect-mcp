#!/usr/bin/env bash
# Mint a Google OAuth2 access token from a service-account JSON key
# (RS256 JWT -> token endpoint), using openssl + curl only.
#
#   GPLAY_TOKEN=$(./gplay-token.sh)   # GOOGLE_PLAY_SERVICE_ACCOUNT_FILE=/path/key.json
#   curl ... -H "Authorization: Bearer $GPLAY_TOKEN"
#
# Service accounts live in Google Cloud Console > IAM & Admin > Service Accounts;
# the account must also be added in Play Console > Users and permissions.
set -euo pipefail

: "${GOOGLE_PLAY_SERVICE_ACCOUNT_FILE:?set GOOGLE_PLAY_SERVICE_ACCOUNT_FILE}"
SCOPES="${GOOGLE_PLAY_SCOPES:-https://www.googleapis.com/auth/androidpublisher https://www.googleapis.com/auth/playdeveloperreporting}"
command -v python3 >/dev/null || { echo "python3 is required to read the JSON key" >&2; exit 1; }

# client_email<TAB>private_key<TAB>token_uri  (private_key keeps its \n escapes)
IFS=$'\t' read -r CLIENT_EMAIL PRIVATE_KEY TOKEN_URI < <(python3 - "$GOOGLE_PLAY_SERVICE_ACCOUNT_FILE" <<'PY'
import json, sys
k = json.load(open(sys.argv[1]))
print("\t".join([k["client_email"], k["private_key"], k.get("token_uri", "https://oauth2.googleapis.com/token")]))
PY
)

KEY_FILE="$(mktemp)"
trap 'rm -f "$KEY_FILE"' EXIT
printf '%b' "$PRIVATE_KEY" > "$KEY_FILE"

b64url() { openssl base64 -A | tr '+/' '-_' | tr -d '='; }

now=$(date +%s)
scope=$(printf '%s' "$SCOPES" | sed 's/ /","/g')
header=$(printf '{"alg":"RS256","typ":"JWT"}' | b64url)
payload=$(printf '{"iss":"%s","scope":"%s","aud":"%s","iat":%s,"exp":%s}' \
  "$CLIENT_EMAIL" "$scope" "$TOKEN_URI" "$now" "$((now + 3600))" | b64url)
input="$header.$payload"
# RS256 is PKCS#1 v1.5 + SHA-256: openssl's output is already the final signature.
sig=$(printf '%s' "$input" | openssl dgst -sha256 -sign "$KEY_FILE" | b64url)

# Exchange the assertion for an access token (cached by Google for ~1 h).
curl -sS "$TOKEN_URI" \
  -H "Content-Type: application/x-www-form-urlencoded" \
  --data-urlencode "grant_type=urn:ietf:params:oauth:grant-type:jwt-bearer" \
  --data-urlencode "assertion=$input.$sig" \
| python3 -c 'import json,sys; print(json.load(sys.stdin)["access_token"])'
