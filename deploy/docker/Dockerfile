# The dedicated server, for hosting a world in a container. The build context is the repository
# root:
#   docker build --file deploy/docker/Dockerfile --tag rustcraft-server .
#   docker run --read-only -v rustcraft-data:/data -p 8000:8000/udp -p 8001:8001/udp rustcraft-server
FROM debian:bookworm-slim AS builder

RUN apt-get update && apt-get install -y --no-install-recommends \
    build-essential \
    ca-certificates \
    clang \
    cmake \
    curl \
    git \
    libasound2-dev \
    libssl-dev \
    libudev-dev \
    libwayland-dev \
    libxkbcommon-dev \
    mold \
    pkg-config \
    && apt-get clean && rm -rf /var/lib/apt/lists/*

ENV PATH="/root/.cargo/bin:${PATH}"
ENV RUSTUP_HOME=/root/.rustup CARGO_HOME=/root/.cargo

# The toolchain comes first, so that its layer survives changes to the sources
RUN curl https://sh.rustup.rs -sSf | sh -s -- -y --default-toolchain none --profile minimal
WORKDIR /app
COPY rust-toolchain.toml ./
RUN rustup toolchain install

COPY . .

# How many jobs cargo runs at once (`docker build --build-arg CARGO_BUILD_JOBS=16`); left unset,
# as many as the builder has cores
ARG CARGO_BUILD_JOBS
# The version the server says (`--version`, its log, its telemetry), as `cargo xtask version` prints
# it: `--build-arg RUSTCRAFT_VERSION=$(cargo xtask version --nightly)`; left unset, the workspace's
ARG RUSTCRAFT_VERSION
# The commit and the branch the server tells in its telemetry (`server/src/main.rs`), since the image
# has no `.git`: `--build-arg RUSTCRAFT_COMMIT=$(git rev-parse --short=7 HEAD)` and
# `--build-arg RUSTCRAFT_BRANCH=$(git rev-parse --abbrev-ref HEAD)`; left unset, `unknown`
ARG RUSTCRAFT_COMMIT
ARG RUSTCRAFT_BRANCH

# Like `just generate-release-folder-server`, but with the features of the server alone: the
# workspace unification of .cargo/config.toml would turn on the `dev` feature of the client, and
# link Bevy as a shared library the image does not have. The mods of the packs are built too
# (`tools/dev/build-mods.sh`, which builds those of the network packs of `games/` as well),
# and the content goes to /content and the network packs to /network with them but without
# their sources. The cache mounts keep the dependencies between builds.
RUN --mount=type=cache,target=/root/.cargo/registry \
    --mount=type=cache,target=/root/.cargo/git \
    --mount=type=cache,target=/app/target \
    cargo build --release --no-default-features -p server --bin server \
    --config 'resolver.feature-unification="selected"' \
    && cp target/release/server /rustcraft-server \
    && sh tools/dev/build-mods.sh \
    && cp -r assets/content /content \
    && rm -rf /content/*/mod \
    && cp -r games /network \
    && rm -rf /network/*/mod \
    && for pack in /network/*/; do \
        [ -f "$pack/gameplay.wasm" ] || [ -f "$pack/worldgen.wasm" ] \
        || { echo "the network pack $pack has no mod built" >&2; exit 1; }; \
    done


FROM debian:bookworm-slim

RUN apt-get update && apt-get install -y --no-install-recommends \
    libasound2 \
    libudev1 \
    libwayland-client0 \
    && apt-get clean && rm -rf /var/lib/apt/lists/*

RUN useradd --uid 10001 --no-create-home --home-dir /data --shell /usr/sbin/nologin rustcraft \
    && mkdir /data && chown rustcraft /data

COPY --from=builder /rustcraft-server /usr/local/bin/rustcraft-server
# The content files, which define the blocks and items: the server cannot start without them.
# The packs carry their built mods
COPY --from=builder /content /usr/local/share/rustcraft/content
# The packs of the official network (lobby, games), their mods built: `--network-pack <name>`
# runs `network/<name>/` beside `content/` (`server/src/init.rs`, `network_folder`), as the realm
# agent asks for a lobby or a game (`hub/realm-agent/src/spec.rs`)
COPY --from=builder /network /usr/local/share/rustcraft/network
# The mods compiled once, here, into the cache of compiled mods the server reads (read only at
# run time): a world then loads them in milliseconds, where it compiled each one at its start
# (the Abyss's worldgen took seconds on the one processor of a realm). The cache is keyed by
# the bytes of each mod and the processor's features: a server on another processor compiles
# them as before.
ENV XDG_CACHE_HOME=/usr/local/share/rustcraft/cache
RUN rustcraft-server --assets-folder-path /usr/local/share/rustcraft --precompile-mods

USER rustcraft
ENV HOME=/data
WORKDIR /data
VOLUME /data

# The game port and the status port, which is the game port + 1
EXPOSE 8000/udp 8001/udp

ENTRYPOINT ["rustcraft-server", "--game-folder-path", "/data", \
            "--assets-folder-path", "/usr/local/share/rustcraft"]
CMD ["--world", "world", "--port", "8000"]
