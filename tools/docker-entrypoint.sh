#!/bin/sh
# Container entry for tektomancer-server. With no arguments it serves the world
# mounted at /worlds/world on 0.0.0.0:8787 with the best library the image
# holds (the AI library stacked over the placeholder when present, else the
# placeholder alone). TEKTOMANCER_LIBRARY overrides the library, TEKTOMANCER_WORLD the
# world path. TEKTOMANCER_MEMORY_MIB, read by tektomancer-server itself, caps the
# process (--memory-mib). With arguments, they go to tektomancer-server verbatim.
set -eu

if [ "$#" -gt 0 ]; then
    exec tektomancer-server "$@"
fi

lib="${TEKTOMANCER_LIBRARY:-}"
if [ -z "$lib" ]; then
    if [ -f /opt/tektomancer/library/ai/catalog.json ]; then
        lib=/opt/tektomancer/library/ai:/opt/tektomancer/library/placeholder
    else
        lib=/opt/tektomancer/library/placeholder
    fi
fi

exec tektomancer-server --world "${TEKTOMANCER_WORLD:-/worlds/world}" --host 0.0.0.0 \
    --port 8787 --library "$lib"
