#!/bin/sh
set -eu
umask 077
# Fail closed if persistent storage is missing, even on first boot.
mountpoint -q /data || { echo "Mount a persistent volume at /data" >&2; exit 1; }
chown 10001:10001 /data
exec setpriv --reuid=10001 --regid=10001 --clear-groups --no-new-privs \
    synapse-server serve-proxy /data/portal
