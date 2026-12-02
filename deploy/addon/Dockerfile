# The Home Assistant add-on image (P8.13.4, ADR 0048, plan D40).
#
# No Rust build here: the release workflow copies the release binary of the matching
# architecture next to this file as `floorlight-<arch>` (Docker's TARGETARCH: amd64,
# arm64) and builds one image per HA architecture. No RUN step runs on the target
# architecture, so building the arm64 image on an amd64 runner needs no emulation: the
# CA certificates come from a stage on the build platform (they are the same files on
# every architecture).
#
# Base: Debian 13 "trixie" (glibc 2.41). The amd64 binary is built on ubuntu-latest
# (glibc 2.39), so bookworm (2.36) could refuse to load it (phase 8 review I3).
FROM --platform=$BUILDPLATFORM debian:trixie-slim AS certs
RUN apt-get update \
 && apt-get install -y --no-install-recommends ca-certificates \
 && rm -rf /var/lib/apt/lists/*

FROM debian:trixie-slim

ARG TARGETARCH
ARG VERSION=dev

LABEL io.hass.type="addon" \
      io.hass.version="${VERSION}" \
      org.opencontainers.image.title="floorlight" \
      org.opencontainers.image.description="3D smart-home dashboard for Home Assistant" \
      org.opencontainers.image.source="https://github.com/TexhFexLabs/floorlight" \
      org.opencontainers.image.licenses="MIT OR Apache-2.0"

# HTTPS from the add-on (artwork URLs, extra sources) needs a trust store (review I3)
COPY --from=certs /etc/ssl/certs/ca-certificates.crt /etc/ssl/certs/ca-certificates.crt
COPY floorlight-${TARGETARCH} /usr/bin/floorlight

# 7420: paired native clients (option direct_port); 7421: the ingress panel
EXPOSE 7420 7421

# SUPERVISOR_TOKEN switches the binary into add-on mode (files in /data, HA through the
# Supervisor proxy); the role is forced to hub there.
ENTRYPOINT ["/usr/bin/floorlight", "--role", "hub"]
