# webd on minime: potHole in a web browser (rs/bins/webd). The binary is built in pothole-rs-build (rs/Dockerfile.build,
# same Debian) and copied next to this file before `docker build` (deploy/minime/deploy-web.sh).
FROM debian:trixie-slim
RUN apt-get update && apt-get install -y --no-install-recommends ca-certificates && rm -rf /var/lib/apt/lists/*
COPY webd /usr/local/bin/
USER 65534:65534
CMD ["webd"]
