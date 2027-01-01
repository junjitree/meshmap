# CoreScope's published image plus our fonts, map style, palette and patch.
# The patch is checked against this exact version: after a version bump, a hunk
# that no longer applies fails the build instead of shipping half a theme.
FROM ghcr.io/kpa-clawbot/corescope:v3.22.0

COPY custom/ /app/public/custom/
COPY patches/ /tmp/patches/
RUN apk add --no-cache --virtual .build patch && \
    patch -d /app/public -p1 --fuzz=0 < /tmp/patches/meshmap.patch && \
    rm -r /tmp/patches && apk del .build
