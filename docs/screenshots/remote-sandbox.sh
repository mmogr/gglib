#!/bin/bash
# A throwaway machine for the remote invite's picture.
#
# usage: GGLIB_LINUX=<folder holding the Linux gglib> ./remote-sandbox.sh up
#        ./remote-sandbox.sh down
#
# An invite's ticket and QR code spell the addresses the machine can be
# reached at: its interfaces' and, once it has reached a relay, the public
# address the relay saw. So the invite in the docs is made where neither is
# this machine's: in a container on a network with no way out, by the Linux
# build from the release being pictured. `up` makes the network and a fresh
# container, so each picture has a new identity, and writes
# ~/.local/share/gglib-demo/sandbox/gglib, which runs gglib in it;
# steps/cli-remote.json puts that folder first on PATH. `down` removes both,
# and the identity with them. Needs podman.
set -euo pipefail

NAME=gglib-shots
SHIM=$HOME/.local/share/gglib-demo/sandbox
# Ubuntu 24.04 for amd64, which is what the release's Linux build runs on,
# named by digest: a pull by tag for another platform would move the tag
# this machine's own containers use.
IMAGE=docker.io/library/ubuntu@sha256:168a88cc61bdd95c8f871e3903d4e0a525e340c2b28a70dadd6d1503ecc7c391

down() {
  podman rm -f "$NAME" >/dev/null 2>&1 || true
  podman network rm "$NAME-net" >/dev/null 2>&1 || true
  rm -rf "$SHIM"
}

case "${1:-}" in
  up)
    [ -x "${GGLIB_LINUX:-}/gglib" ] || { echo "GGLIB_LINUX must name the folder holding the Linux gglib" >&2; exit 2; }
    down
    # Nothing half-made is left when a step fails or the run is stopped.
    trap down ERR INT TERM
    podman network create --internal "$NAME-net" >/dev/null
    # The base image has no certificates, and gglib will not start without
    # any. A copy of this machine's bundle is lent: the bundle is the public
    # list every Mac ships, and /etc itself is not shared with containers.
    mkdir -p "$SHIM"
    cp /etc/ssl/cert.pem "$SHIM/ca.crt"
    podman run -d --name "$NAME" --hostname gglib-demo --platform linux/amd64 --network "$NAME-net" \
      -v "$(cd "$GGLIB_LINUX" && pwd)":/opt/gglib:ro \
      -v "$SHIM/ca.crt":/etc/ssl/certs/ca-certificates.crt:ro \
      "$IMAGE" sleep infinity >/dev/null
    podman exec "$NAME" mkdir -p /demo/home
    printf '#!/bin/bash\nexec %q exec -it -e GGLIB_DATA_DIR=/demo -e HOME=/demo/home -w /demo/home %s /opt/gglib/gglib "$@"\n' \
      "$(command -v podman)" "$NAME" >"$SHIM/gglib"
    chmod +x "$SHIM/gglib"
    trap - ERR INT TERM
    ;;
  down) down ;;
  *)
    echo "usage: GGLIB_LINUX=<folder> $0 up | $0 down" >&2
    exit 2
    ;;
esac
