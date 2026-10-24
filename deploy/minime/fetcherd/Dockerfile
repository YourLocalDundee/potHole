# fetcherd and packd on minime (PLAN-REWRITE.md milestones 6 and 7). The binaries are built in pothole-rs-build
# (rs/Dockerfile.build, same Debian) and copied next to this file before `docker build`. packd runs from the same image
# with `packd` as its command, in fetcherd's process namespace (`--pid container:...`), since LMDB tells its readers
# apart by process id.
FROM debian:trixie-slim
RUN apt-get update && apt-get install -y --no-install-recommends ca-certificates && rm -rf /var/lib/apt/lists/*
COPY fetcherd packd pothole-cli /usr/local/bin/
ENV POTHOLE_LMDB=/data/lmdb
CMD ["fetcherd"]
