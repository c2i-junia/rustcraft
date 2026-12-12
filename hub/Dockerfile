# The hub and its realm agent. The build context is the repository root:
#   docker build --file hub/Dockerfile --target hub --tag rustcraft-hub .
#   docker build --file hub/Dockerfile --target realm-agent --tag rustcraft-realm-agent .
# and the machine's probe, which runs outside Docker (README.md, "The machine's probe"):
#   docker build --file hub/Dockerfile --target probe --output type=local,dest=out .
# The web admin (web/admin), served by the hub under /admin/
FROM oven/bun:1.4.4 AS admin-ui

WORKDIR /admin
COPY web/admin/package.json web/admin/bun.lock ./
RUN bun install --frozen-lockfile
COPY web/admin ./
RUN bun run build


FROM debian:bookworm-slim AS builder

RUN apt-get update && apt-get install -y --no-install-recommends \
    ca-certificates \
    clang \
    curl \
    mold \
    && apt-get clean && rm -rf /var/lib/apt/lists/*

ENV PATH="/root/.cargo/bin:${PATH}"
ENV RUSTUP_HOME=/root/.rustup CARGO_HOME=/root/.cargo

# The toolchain comes first, so that its layer survives changes to the sources
RUN curl https://sh.rustup.rs -sSf | sh -s -- -y --default-toolchain none --profile minimal
WORKDIR /app
COPY rust-toolchain.toml ./
RUN rustup toolchain install

# Only what the hub builds from. The root manifest is there because `crates/protocol` inherits
# its lints from the game's workspace.
COPY Cargo.toml ./
COPY .cargo .cargo
COPY crates/protocol crates/protocol
COPY crates/habitants crates/habitants
COPY hub hub

WORKDIR /app/hub
# How many jobs cargo runs at once (`--build-arg CARGO_BUILD_JOBS=2`, as the updater builds on
# the hub's machine); left unset, as many as the builder has cores
ARG CARGO_BUILD_JOBS
# The commit the hub is built from, which its admin's Pulse shows and compares with main
# (`--build-arg RUSTCRAFT_HUB_COMMIT=$(git rev-parse HEAD)`); `unknown` when not given
ARG RUSTCRAFT_HUB_COMMIT
RUN --mount=type=cache,target=/root/.cargo/registry \
    --mount=type=cache,target=/root/.cargo/git \
    --mount=type=cache,target=/app/hub/target \
    cargo build --release --locked --workspace \
    && cp target/release/rustcraft-hub target/release/rustcraft-realm-agent \
        target/release/rustcraft-probe / \
    && mkdir /telemetry /cloud


# The probe's binary alone, for `--output`: it runs on the machine, under systemd
FROM scratch AS probe

COPY --from=builder /rustcraft-probe /rustcraft-probe


# Before `hub`, which stays the image of a build without --target
FROM gcr.io/distroless/cc-debian12 AS realm-agent

COPY --from=builder /rustcraft-realm-agent /usr/local/bin/rustcraft-realm-agent

# Root, as the owner of the host's docker.sock (root:docker, 0660) whatever the gid of the host's
# docker group: holding that socket is as good as root on the host anyway. The group is the
# hub's (nonroot, 65532), which the agent's socket (0660) gets, so that the hub can connect.
USER 0:65532
ENTRYPOINT ["rustcraft-realm-agent", "--config", "/etc/rustcraft/realm-agent.toml"]


FROM gcr.io/distroless/cc-debian12 AS hub

COPY --from=builder /rustcraft-hub /usr/local/bin/rustcraft-hub
COPY --from=admin-ui /admin/build /usr/share/rustcraft-hub/admin
# The perf viewer, which opens a player's snapshot at /admin/perf-viewer/?url=
COPY tools/perf-viewer/index.html tools/perf-viewer/analysis.js tools/perf-viewer/app.js \
    /usr/share/rustcraft-hub/admin/perf-viewer/
# The folder of the telemetry's snapshots, the hub's: a new volume mounted there takes its owner
COPY --from=builder --chown=65532:65532 /telemetry /var/lib/rustcraft-hub/telemetry
# The folder of the worlds of the cloud, likewise
COPY --from=builder --chown=65532:65532 /cloud /var/lib/rustcraft-hub/cloud

# The commit again, on the image: the updater reads it to tell whether an update changes the hub
# (deploy/systemd/rustcraft-update.sh, `hub_commit`). Not on the agent's image, which stays the same
# from one commit to the next as long as its binary does.
ARG RUSTCRAFT_HUB_COMMIT
LABEL dev.rustcraft.hub-commit="${RUSTCRAFT_HUB_COMMIT}"

USER nonroot
ENTRYPOINT ["rustcraft-hub", "serve"]
