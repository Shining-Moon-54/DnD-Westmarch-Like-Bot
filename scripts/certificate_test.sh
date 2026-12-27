#!/bin/sh
# Get certificates from Pebble, the test server of Let's Encrypt:
#   go install github.com/letsencrypt/pebble/v2/cmd/pebble@v2.10.3
#   scripts/certificate_test.sh [path to pebble]
# Pebble asks this computer only; nothing reaches the internet.
set -eu
pebble=${1:-pebble}
folder=$(mktemp -d)
trap 'kill "$server" 2>/dev/null || true; rm -r "$folder"' EXIT
server=

# Pebble itself needs a certificate for "localhost".
openssl req -x509 -newkey ec -pkeyopt ec_paramgen_curve:prime256v1 -nodes -days 2 \
  -subj "/CN=Pebble test" -addext "subjectAltName=DNS:localhost" \
  -addext "basicConstraints=critical,CA:FALSE" \
  -keyout "$folder/key.pem" -out "$folder/root.pem" 2>/dev/null
cat > "$folder/config.json" <<EOF
{ "pebble": {
  "listenAddress": "127.0.0.1:14000",
  "certificate": "$folder/root.pem",
  "privateKey": "$folder/key.pem",
  "httpPort": 14002,
  "tlsPort": 14001,
  "ocspResponderURL": "",
  "externalAccountBindingRequired": false
} }
EOF
PEBBLE_VA_NOSLEEP=1 "$pebble" -config "$folder/config.json" > "$folder/log" 2>&1 &
server=$!
sleep 1

export PEBBLE_ROOT="$folder/root.pem"
export PEBBLE_DIRECTORY="https://localhost:14000/dir"
export PEBBLE_TARGET="127.0.0.1:14001"
cargo test --locked -p westmarch certificates_come_from_an_authority -- --ignored || {
  cat "$folder/log"
  exit 1
}
