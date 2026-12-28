FROM rust:1.100.0-slim-bookworm@sha256:bb875b0f8ce726053e259034848c471840e96bfe591fd52556178ae9a05e6126 AS build
WORKDIR /src
COPY . .
RUN cargo build --locked --release -p synapse-server --bin synapse-server

FROM debian:bookworm-slim@sha256:8fc23199a66929a35c183c2592c022cd5a99f07fd512fc0e1b9cee4b7329fe2c
RUN apt-get update && apt-get install -y --no-install-recommends git ca-certificates \
    && apt-get clean && rm -r /var/lib/apt/lists/*
COPY --from=build /src/target/release/synapse-server /usr/local/bin/
COPY server/start-container.sh /usr/local/bin/
ENV PORT=8080
EXPOSE 8080
ENTRYPOINT ["/bin/sh", "/usr/local/bin/start-container.sh"]
