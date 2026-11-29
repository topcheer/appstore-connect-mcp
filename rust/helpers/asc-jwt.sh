#!/usr/bin/env bash
# Mint an App Store Connect API JWT (ES256) from a .p8 key, using openssl only.
#
#   ASC_JWT=$(./asc-jwt.sh)          # reads APP_STORE_CONNECT_ISSUER_ID / _KEY_ID / _P8_FILE
#   curl ... -H "Authorization: Bearer $ASC_JWT"
#
# Tokens are valid for 20 minutes; Apple rejects `exp` > 20 minutes ahead.
set -euo pipefail

: "${APP_STORE_CONNECT_ISSUER_ID:?set APP_STORE_CONNECT_ISSUER_ID}"
: "${APP_STORE_CONNECT_KEY_ID:?set APP_STORE_CONNECT_KEY_ID}"
P8_FILE="${APP_STORE_CONNECT_P8_FILE:-$HOME/.appstoreconnect/private_keys/AuthKey_${APP_STORE_CONNECT_KEY_ID}.p8}"
[ -f "$P8_FILE" ] || { echo "key file not found: $P8_FILE" >&2; exit 1; }

b64url() { openssl base64 -A | tr '+/' '-_' | tr -d '='; }

now=$(date +%s)
header=$(printf '{"alg":"ES256","kid":"%s","typ":"JWT"}' "$APP_STORE_CONNECT_KEY_ID" | b64url)
payload=$(printf '{"iss":"%s","iat":%s,"exp":%s,"aud":"appstoreconnect-v1"}' "$APP_STORE_CONNECT_ISSUER_ID" "$now" "$((now + 1200))" | b64url)
input="$header.$payload"

# openssl signs with DER (r,s); ES256 needs the raw P1363 concatenation.
der=$(printf '%s' "$input" | openssl dgst -sha256 -sign "$P8_FILE" | openssl enc -base64 -A)
sig=$(printf '%s' "$der" | openssl asn1parse -inform DER - 2>/dev/null \
  | awk '/INTEGER/ { gsub(/:/, "", $NF); printf "%s", (length($NF) % 2 ? "0" $NF : $NF) }' \
  | xxd -r -p | b64url)

printf '%s.%s' "$input" "$sig"
