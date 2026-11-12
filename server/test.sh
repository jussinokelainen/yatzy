#!/usr/bin/env bash
# Runs the server test suite. When TEST_DATABASE_URL is not set, a throwaway
# postgres container is started for the duration of the run, so the tests
# never touch the real database.
set -euo pipefail

cd "$(dirname "$0")"

if [[ -n "${TEST_DATABASE_URL:-}" ]]; then
    exec cargo test "$@"
fi

if ! command -v docker >/dev/null 2>&1; then
    echo "docker is required to start the test database" >&2
    exit 1
fi

CONTAINER="yatzy-tests-$$-$RANDOM"

cleanup() {
    docker rm -f "$CONTAINER" >/dev/null 2>&1 || true
}
trap cleanup EXIT

POSTGRES_IMAGE="${POSTGRES_IMAGE:-postgres:latest}"
echo "Starting a throwaway postgres container ($POSTGRES_IMAGE)..."

docker run --rm --detach --name "$CONTAINER" \
    --env POSTGRES_USER=postgres \
    --env POSTGRES_PASSWORD=postgres \
    --env POSTGRES_DB=postgres \
    --publish 127.0.0.1::5432 \
    "$POSTGRES_IMAGE" >/dev/null

HOST_PORT="$(docker port "$CONTAINER" 5432/tcp | head -n 1 | sed 's/.*://')"
if [[ -z "$HOST_PORT" ]]; then
    echo "could not find the port of the test database" >&2
    exit 1
fi

READY=0
for _ in $(seq 1 120); do
    # Connect over tcp: during the initial setup the image starts a temporary
    # server that only listens on the unix socket. Checking that socket would
    # report ready while the real server is not up yet.
    if docker exec "$CONTAINER" \
        pg_isready -h 127.0.0.1 -p 5432 -U postgres -d postgres >/dev/null 2>&1; then
        READY=1
        break
    fi
    sleep 0.5
done

if [[ "$READY" != 1 ]]; then
    echo "the test database did not start:" >&2
    docker logs "$CONTAINER" >&2 || true
    exit 1
fi

echo "Test database ready on port $HOST_PORT. Running tests..."
echo

TEST_DATABASE_URL="postgres://postgres:postgres@127.0.0.1:${HOST_PORT}/postgres" \
    cargo llvm-cov "$@"
