# fetcherd on minime (PLAN-REWRITE.md milestone 6). The binary is built in pothole-rs-build (rs/Dockerfile.build, same
# Debian) and copied next to this file before `docker build`.
FROM debian:trixie-slim
RUN apt-get update && apt-get install -y --no-install-recommends ca-certificates && rm -rf /var/lib/apt/lists/*
COPY fetcherd pothole-cli /usr/local/bin/
ENV POTHOLE_LMDB=/data/lmdb
CMD ["fetcherd"]
