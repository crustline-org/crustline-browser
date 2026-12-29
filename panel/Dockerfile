# The panel as a container. Build it in the root of the repository, because
# it shares two pictures with the site: docker build -t panel -f panel/Dockerfile .
FROM rust:1-trixie AS build
WORKDIR /code/panel
COPY site/favicon.png ../site/
COPY site/assets/logo.png ../site/assets/
COPY panel/Cargo.toml panel/Cargo.lock ./
COPY panel/src src
COPY panel/page page
RUN cargo build --release --locked && mkdir /empty

FROM gcr.io/distroless/cc-debian13
LABEL org.opencontainers.image.title="OpenTrack panel" \
      org.opencontainers.image.source="https://github.com/crustline-org/crustline-browser" \
      org.opencontainers.image.licenses="Apache-2.0"
COPY --from=build /code/panel/target/release/opentrack-panel /usr/local/bin/
# A new volume takes over the owner of the directory.
COPY --from=build --chown=10001:10001 /empty /data
USER 10001:10001
VOLUME /data
EXPOSE 8090
STOPSIGNAL SIGTERM
# In a container, only the proxy of the hosting reaches the port.
ENTRYPOINT ["opentrack-panel", "--listen", "0.0.0.0:8090", "--behind-proxy", "--database", "/data/panel.db"]
