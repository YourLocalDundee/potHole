# potHole's server for minime on Bun (no Node at run time). From the project folder:
#   docker build -f deploy/bun/Dockerfile -t pothole-server .
# Node is only the build tool for the web page (Vite, in mobile/). The run image is Ubuntu 26.04 with the same
# Perl packages as minime itself: Dutchie answers minime's Perl and refuses its curl, and what gets through
# depends on the TLS library (HANDOFF.md, "Step 2 retry from minime").

FROM node:26-slim AS web
# The page's libraries (React, MapLibre, Terra Draw) are the project's; Vite and its React plugin are mobile/'s.
WORKDIR /src
COPY package.json package-lock.json ./
RUN npm ci --omit=dev --no-audit --no-fund
WORKDIR /src/mobile
COPY mobile/package.json mobile/package-lock.json ./
RUN npm ci --no-audit --no-fund
WORKDIR /src
COPY tsconfig.json ./
COPY src ./src
COPY public ./public
COPY mobile ./mobile
RUN cd mobile && npx vite build --mode web

FROM oven/bun:1 AS bun

FROM ubuntu:26.04
RUN apt-get update \
 && apt-get install -y --no-install-recommends ca-certificates curl perl libwww-perl liblwp-protocol-https-perl \
      libio-socket-ssl-perl postgresql-client \
 && rm -rf /var/lib/apt/lists/*
COPY --from=bun /usr/local/bin/bun /usr/local/bin/bun
WORKDIR /app
COPY deploy/bun/package.json ./package.json
RUN bun install --production
COPY tsconfig.json ./
COPY db ./db
COPY src ./src
COPY deploy/bun ./deploy/bun
# The routes import next/server only for connection(): a stand-in package instead of Next.
RUN mkdir -p node_modules/next && cp deploy/bun/next-stub/* node_modules/next/
COPY --from=web /src/mobile/dist-web ./mobile/dist-web
RUN mkdir -p /data/cache && chown -R ubuntu:ubuntu /data
ENV NODE_ENV=production CACHE_DIR=/data/cache
USER ubuntu
EXPOSE 8380
CMD ["bun", "deploy/bun/start.ts"]
