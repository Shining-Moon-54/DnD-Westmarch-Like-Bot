#!/bin/sh
# Test the community data on a real PostgreSQL server, which this script starts
# in a temporary folder:
#   scripts/postgres_test.sh [folder with initdb and pg_ctl]
# Nothing reaches the internet.
set -eu
programs=${1:-$(ls -d /usr/lib/postgresql/*/bin | sort -V | tail -1)}
port=54329
folder=$(mktemp -d)
data="$folder/data"
mkdir "$data"
# PostgreSQL refuses to run as root.
as_user() { "$@"; }
if [ "$(id -u)" = 0 ]; then
  chmod 755 "$folder"
  chown postgres "$data"
  as_user() { runuser -u postgres -- "$@"; }
fi
trap 'as_user "$programs/pg_ctl" -D "$data" -m immediate stop >/dev/null || true; rm -r "$folder"' EXIT

openssl req -x509 -newkey ec -pkeyopt ec_paramgen_curve:prime256v1 -nodes -days 2 \
  -subj "/CN=PostgreSQL test" -addext "subjectAltName=DNS:localhost" \
  -addext "basicConstraints=critical,CA:FALSE" \
  -keyout "$folder/key.pem" -out "$folder/root.pem" 2>/dev/null
echo secret > "$folder/password"
chmod 644 "$folder/password"
as_user "$programs/initdb" -D "$data" -U westmarch --pwfile="$folder/password" \
  --auth=scram-sha-256 --locale=C.UTF-8 --encoding=UTF8 >/dev/null
cp "$folder/root.pem" "$data/server.crt"
cp "$folder/key.pem" "$data/server.key"
[ "$(id -u)" != 0 ] || chown postgres "$data/server.crt" "$data/server.key"
chmod 600 "$data/server.key"
as_user "$programs/pg_ctl" -D "$data" -w -l "$data/log" \
  -o "-p $port -c listen_addresses=127.0.0.1 -c unix_socket_directories='' -c ssl=on -c max_connections=200" \
  start >/dev/null

server="postgresql://westmarch:secret@127.0.0.1:$port/"
# The usual tests of the core, but with a server, and those for its problems.
WESTMARCH_TEST_POSTGRES="$server" cargo test --locked -p westmarch-core --tests
WESTMARCH_TEST_POSTGRES="$server" cargo test --locked -p westmarch-core --test server -- --ignored
# Moving with the program itself, encrypted.
WESTMARCH_TEST_POSTGRES="postgresql://westmarch:secret@localhost:$port/postgres?sslmode=require" \
  WESTMARCH_TEST_ROOT="$folder/root.pem" \
  cargo test --locked -p westmarch --test cli data_moves_to_a_server -- --ignored
