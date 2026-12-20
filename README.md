<p align="center"><br><img src="./icon.png" width="128" height="128" alt="Turbo engine" /></p>
<h2 align="center">Turbo Cache Server</h2>
<p align="center">
  <a href="https://turbo.build/repo">Turborepo</a> remote cache server, <a href="https://turbo.build/repo/docs/core-concepts/remote-caching#self-hosting">API-compliant</a> as a GitHub Action or Docker with S3-compatible storage support.
</p>

## Trusted by folks at

<div>
  <img src="used_by.png"/>
</div>

### How can I use this in my monorepo?

Make sure that you have an S3-compatible storage available. We currently tested
with:

- [Amazon S3](https://aws.amazon.com/s3/)
- [Cloudflare R2](https://www.cloudflare.com/en-gb/developer-platform/r2/)
- [RustFS](https://github.com/rustfs/rustfs)

The GitHub Action supports both **Linux** (`x64` and `arm64`) and **macOS Apple Silicon** (`arm64` only; Intel macOS is no longer supported) runners. Here is how to use it:

1.  In your workflow files, add the following global environment variables:

    ```yml
    env:
      TURBO_API: "http://127.0.0.1:8585"
      TURBO_TEAM: "NAME_OF_YOUR_REPO_HERE"
      # TURBO_TOKEN is required by Turborepo to enable remote caching.
      # The cache server only validates it when TURBO_TOKEN is also set
      # on the server itself — otherwise the server accepts any value.
      # See the "Authentication" section below for details.
      TURBO_TOKEN: "secret-turbo-token"
    ```

1.  In the same workflow file, after checking out your code,
    start the Turbo Cache Server in the background:

    ````yml
        - name: Checkout repository
          uses: actions/checkout@3d3c42e5aac5ba805825da76410c181273ba90b1 # v7.0.1

        - name: Turborepo Cache Server
          # Pin the action to a release commit SHA; keep its version in the comment.
          # As we don't ship the latest versions of the binary on the main branch
          # PLEASE see the latest versions here:
          # https://github.com/brunojppb/turbo-cache-server/releases
          uses: brunojppb/turbo-cache-server@2b77989368f018dcd51ecfa31712f9b2d8a1aed6 # 4.0.21
          env:
            # An empty value counts as unset.
            PORT: "8585"
            S3_BUCKET_NAME: your-bucket-name-here
            # Region defaults to "eu-central-1"
            S3_REGION: "eu-central-1"
            # Optional: If you need to provide specific auth keys, separate from default AWS credentials.
            # Set both keys or neither. With only one set, the server stops at startup.
            S3_ACCESS_KEY: ${{ secrets.S3_ACCESS_KEY }}
            S3_SECRET_KEY: ${{ secrets.S3_SECRET_KEY }}
            # Optional: If not using AWS, provide endpoint like `https://rustfs` for your instance.
            S3_ENDPOINT: ${{ secrets.S3_ENDPOINT }}
            # Optional: If your S3-compatible store does not support requests
            # like https://bucket.hostname.domain/. Setting `S3_USE_PATH_STYLE`
            # to true configures the S3 client to make requests like
            # https://hostname.domain/bucket instead.
            # Accepts true/false/1/0/yes/no in any case. Defaults to false.
            S3_USE_PATH_STYLE: false
            # Optional: Enable server-side encryption for stored artifacts.
            # Valid values: AES256, aws:kms, aws:kms:dsse, aws:fsx
            S3_SERVER_SIDE_ENCRYPTION: "AES256"

        # Now you can run your turborepo tasks and rely on the cache server
        # available in the background to provide previously built artifacts (cache hits)
        # and let Turborepo upload new artifacts when there is a cache miss.
        - name: Run tasks
          run: turbo run test build typecheck
        ```
    ````

And that is all you need to use our remote cache server for Turborepo. As a
reference, take a look at
[this example workflow file](https://github.com/brunojppb/turbo-decay/blob/main/.github/workflows/ci.yml)
for inspiration.

> [!NOTE]
> These environment variables are required by Turborepo so it can call
> the Turbo Cache Server with the right HTTP body, headers and query strings.
> These environment variables are necessary so the Turborepo binary can identify
> the Remote Cache feature is enabled and can use them across all steps. You can
> [read more about this here](https://turbo.build/repo/docs/ci#setup) on the
> Turborepo official docs.

## Gitlab support

For folks using Gitlab or any other CI environment that supports Docker,
you can run the Turbo Cache Server as a docker container:

```shell
docker run \
  -e S3_ACCESS_KEY=KEY \
  -e S3_SECRET_KEY=SECRET \
  -e S3_BUCKET_NAME=my_cache_bucket \
  -e S3_ENDPOINT=https://s3_endpoint_here \
  -e S3_REGION=eu \
  -e S3_SERVER_SIDE_ENCRYPTION=AES256 \
  # Optional: enables authentication. See "Authentication" below.
  -e TURBO_TOKEN=secret-turbo-token \
  -p "8000:8000" \
  ghcr.io/brunojppb/turbo-cache-server:latest
```

The image runs as UID/GID 65532. To write log files, set `LOGS_DIRECTORY=/logs`
and mount a volume there, for example
`-e LOGS_DIRECTORY=/logs -v decay-logs:/logs`. In Kubernetes, set
`securityContext.fsGroup: 65532` for a persistent volume.

## Authentication

Turbo Cache Server runs **without authentication by default**. This is an
intentional design decision: in the vast majority of deployments the server
sits behind a private network (a VPC, a Kubernetes cluster, or a GitHub
Actions runner) where only trusted sources can reach it, and requiring a
shared token adds overhead without a meaningful security benefit.

To enable authentication, set the `TURBO_TOKEN` environment variable on the
server. When set, every incoming request must include an
`Authorization: Bearer <TURBO_TOKEN>` header or it will be rejected with
`401 Unauthorized`. Turborepo clients read their own `TURBO_TOKEN` env var
and send this header automatically, so the server-side and client-side
values must match.

The server reads the `Bearer` scheme in any case, as HTTP requires. It
compares the token itself in constant time, so the time a rejection takes
does not tell an attacker how much of a guess was correct. A rejected
request returns a JSON body that says whether the header was missing or the
token was wrong:

```json
{ "error": "Invalid TURBO_TOKEN" }
```

When `TURBO_TOKEN` is unset on the server, the authentication middleware is
bypassed entirely and any `Authorization` header on incoming requests is
ignored.

> [!TIP]
> If you expose the cache server to the public internet, or to networks you
> do not fully control, you should set `TURBO_TOKEN` on the server.

## Deploying to Kubernetes

Turbo Cache Server is a cloud-native, stateless application that runs seamlessly in Kubernetes environments. This makes it ideal for horizontally scaled deployments across multiple pods.

### Prerequisites

- A Kubernetes cluster (v1.20 or higher recommended)
- `kubectl` configured to access your cluster
- An S3-compatible storage bucket configured
- S3 credentials stored as Kubernetes secrets

### Minimal Deployment Configuration

Below is a minimal setup to deploy Turbo Cache Server to your Kubernetes cluster:

#### 1. Create a Secret for S3 Credentials

```yaml
apiVersion: v1
kind: Secret
metadata:
  name: turbo-cache-s3-credentials
  namespace: default
type: Opaque
stringData:
  S3_ACCESS_KEY: "your-access-key-here"
  S3_SECRET_KEY: "your-secret-key-here"
  # Optional: omit to run without authentication. See "Authentication" above.
  TURBO_TOKEN: "secret-turbo-token"
```

Apply the secret:

```shell
kubectl apply -f turbo-cache-secret.yaml
```

#### 2. Create a Deployment

```yaml
apiVersion: apps/v1
kind: Deployment
metadata:
  name: turbo-cache-server
  namespace: default
spec:
  replicas: 2 # Scale horizontally as needed
  selector:
    matchLabels:
      app: turbo-cache-server
  template:
    metadata:
      labels:
        app: turbo-cache-server
    spec:
      containers:
        - name: turbo-cache-server
          image: ghcr.io/brunojppb/turbo-cache-server:latest
          ports:
            - containerPort: 8000
              name: http
          env:
            - name: PORT
              value: "8000"
            - name: S3_BUCKET_NAME
              value: "your-bucket-name-here"
            - name: S3_REGION
              value: "eu-central-1"
            - name: S3_ACCESS_KEY
              valueFrom:
                secretKeyRef:
                  name: turbo-cache-s3-credentials
                  key: S3_ACCESS_KEY
            - name: S3_SECRET_KEY
              valueFrom:
                secretKeyRef:
                  name: turbo-cache-s3-credentials
                  key: S3_SECRET_KEY
            # Optional: only needed when authentication is enabled.
            - name: TURBO_TOKEN
              valueFrom:
                secretKeyRef:
                  name: turbo-cache-s3-credentials
                  key: TURBO_TOKEN
            - name: S3_ENDPOINT
              value: "https://your-s3-endpoint.com"
            - name: S3_SERVER_SIDE_ENCRYPTION
              value: "AES256"
          resources:
            requests:
              memory: "128Mi"
              cpu: "100m"
            limits:
              memory: "256Mi"
              cpu: "500m"
          livenessProbe:
            httpGet:
              path: /management/health
              port: 8000
            initialDelaySeconds: 10
            periodSeconds: 10
          readinessProbe:
            httpGet:
              path: /management/health
              port: 8000
            initialDelaySeconds: 5
            periodSeconds: 5
```

Apply the deployment:

```shell
kubectl apply -f turbo-cache-deployment.yaml
```

#### 3. Create a Service

```yaml
apiVersion: v1
kind: Service
metadata:
  name: turbo-cache-server
  namespace: default
spec:
  selector:
    app: turbo-cache-server
  ports:
    - protocol: TCP
      port: 8000
      targetPort: 8000
  type: ClusterIP
```

Apply the service:

```shell
kubectl apply -f turbo-cache-service.yaml
```

Artifacts are uploaded to S3 using streaming rather than full in-memory buffering. There is no server-side setting for enforcing payload size, so size limits should be enforced by your reverse proxy, ingress, load balancer, or storage policy if you need them.

#### 4. (Optional) Create an Ingress

If you need to expose the service externally:

```yaml
apiVersion: networking.k8s.io/v1
kind: Ingress
metadata:
  name: turbo-cache-ingress
  namespace: default
  annotations:
    # Configure based on your ingress controller
    # nginx.ingress.kubernetes.io/rewrite-target: /
spec:
  rules:
    - host: turbo.yourdomain.com
      http:
        paths:
          - path: /
            pathType: Prefix
            backend:
              service:
                name: turbo-cache-server
                port:
                  number: 8000
```

Apply the ingress:

```shell
kubectl apply -f turbo-cache-ingress.yaml
```

### Configuring Turborepo

Once deployed, configure your Turborepo clients to use the Kubernetes service:

```shell
export TURBO_API="http://turbo-cache-server.default.svc.cluster.local:8000"
export TURBO_TEAM="your-team-name"
export TURBO_TOKEN="secret-turbo-token"
```

For external access through ingress:

```shell
export TURBO_API="https://turbo.yourdomain.com"
export TURBO_TEAM="your-team-name"
export TURBO_TOKEN="secret-turbo-token"
```

The server accepts a team of ASCII letters, digits, `-`, `_` and `.`, up to 255 bytes. It accepts a hash of the same characters, up to 128 bytes. Other values get 400 on upload and 404 on download, which Turborepo treats as a cache miss. The rule lives in `src/domain.rs`.

## Managing Cache Storage with Lifecycle Rules

As your cache grows over time, you may want to automatically expire old cache entries to control storage usage and costs. Since Turbo Cache Server uses S3-compatible storage, you can configure bucket lifecycle rules to automatically delete objects after a specified period.

> [!NOTE]
> Lifecycle rules are configured at the S3 bucket level, not within the Turbo Cache Server itself. This allows you to manage storage independently of the cache server configuration.

### Setting up Object Expiration

Object expiration is based on the last modified time of objects in your bucket. You can configure expiration in two ways:

- **Days**: Objects will be deleted after a specified number of days (most common for a long running cache-server)
- **Date**: Objects will be deleted on a specific date

### AWS S3 and S3-Compatible Providers

For AWS S3, Cloudflare R2, RustFS, and other S3-compatible providers, you can use the AWS CLI to configure lifecycle rules.

#### Expire objects after 30 days

Create a JSON file named `lifecycle.json` with the following content:

```json
{
  "Rules": [
    {
      "Status": "Enabled",
      "Filter": {},
      "Expiration": {
        "Days": 30
      },
      "AbortIncompleteMultipartUpload": {
        "DaysAfterInitiation": 1
      }
    }
  ]
}
```

The server streams large uploads to S3 in parts. If the server stops before it aborts a failed upload, parts stay in the bucket. This happens after a dropped connection or a restart. Parts also stay when the abort request fails. S3 bills for these parts until the `AbortIncompleteMultipartUpload` rule removes them.

Then apply the lifecycle configuration to your bucket:

```shell
aws s3api put-bucket-lifecycle-configuration \
  --bucket your-bucket-name \
  --lifecycle-configuration file://lifecycle.json
```

#### Expire objects on a specific date

You can also set a specific expiration date:

```json
{
  "Rules": [
    {
      "Status": "Enabled",
      "Expiration": {
        "Date": "2025-12-31T00:00:00Z"
      }
    }
  ]
}
```

### Provider-Specific Notes

- **AWS S3**: Full lifecycle management support. See the [AWS S3 Lifecycle documentation](https://docs.aws.amazon.com/AmazonS3/latest/userguide/lifecycle-expire-general-considerations.html) for advanced options like transitioning to different storage classes.
- **Cloudflare R2**: Supports S3-compatible lifecycle API. Use the same AWS CLI commands with your R2 endpoint.
- **Tigris**: Supports object expiration via lifecycle rules. See the [Tigris object expiration documentation](https://www.tigrisdata.com/docs/buckets/objects-expiration/) for details.
- **RustFS**: Use the AWS CLI with your RustFS endpoint when your deployment exposes the S3 lifecycle APIs.

### Important Considerations

- **Lifecycle rules apply to all objects** in the bucket. If you're using the bucket for other purposes, consider using a dedicated bucket for cache storage or add filters to your lifecycle rules.
- **Expiration is asynchronous**: There may be a delay between the expiration date and when objects are actually removed.
- **Versioning**: If your bucket has versioning enabled, expiration rules apply only to current object versions. You may need separate rules for noncurrent versions.

## OpenTelemetry Support

Turbo Cache Server includes built-in support for [OpenTelemetry](https://opentelemetry.io/), providing distributed tracing and metrics collection out of the box. This enables you to monitor your cache server's performance and troubleshoot issues using industry-standard observability tools.

### Features

- **Distributed Tracing**: Track request flows through your cache server with detailed span data
- **Metrics Collection**: Count cache hits, misses, stores and errors, and watch the process CPU and memory
- **OTLP Export**: Exports over gRPC, HTTP/protobuf or HTTP/JSON, to `http` or `https` endpoints
- **Clean Shutdown**: On `SIGTERM` or `SIGINT`, the server first waits up to 30 seconds for open requests to finish. Then it sends the spans and metrics it still holds, for up to 5 seconds. Set the stop grace period to cover both steps: `docker stop` kills the process after 10 seconds by default, and Kubernetes kills it after 30 seconds
- **Industry Standard**: Compatible with any OpenTelemetry-compliant backend

### Service Identification

By default, all traces and metrics are tagged with the service name **`decay`** (the internal Rust crate name). You'll see this identifier in your observability platform when filtering or querying telemetry data. To use a different identifier, set the [`OTEL_SERVICE_NAME`](https://opentelemetry.io/docs/specs/otel/configuration/sdk-environment-variables/#general-sdk-configuration) environment variable:

```shell
export OTEL_SERVICE_NAME="turbo-cache-server"
```

### Supported Platforms

The OpenTelemetry integration works with all major observability SaaS platforms and open-source tools:

- **Commercial Platforms**: [Datadog](https://www.datadoghq.com/), [New Relic](https://newrelic.com/), [Honeycomb](https://www.honeycomb.io/), [Lightstep](https://lightstep.com/), [Dynatrace](https://www.dynatrace.com/)
- **Open Source**: [Jaeger](https://www.jaegertracing.io/), [Prometheus](https://prometheus.io/), [Grafana Tempo](https://grafana.com/oss/tempo/), [Zipkin](https://zipkin.io/)

### Disabling OpenTelemetry

If you don't need telemetry, you can disable the OpenTelemetry SDK entirely by setting the `OTEL_SDK_DISABLED` environment variable to `true`. This follows the [OpenTelemetry specification](https://opentelemetry.io/docs/specs/otel/configuration/sdk-environment-variables/#general-sdk-configuration) for disabling the SDK.

```shell
export OTEL_SDK_DISABLED="true"
```

When disabled, no OTLP exporters or system metric collectors will be initialized, and no connections will be attempted to any collector endpoint. Standard console and file logging will continue to work normally.

### Metrics

The server emits these instruments:

| Instrument | Type | Attributes |
| --- | --- | --- |
| `decay.cache.requests` | Counter | `operation`: `get`, `head` or `put`. `result`: `hit`, `miss`, `error` or `stored` |
| `system.cpu.utilization` | Gauge | |
| `system.memory.usage` | Gauge | |
| `system.memory.virtual` | Gauge | |

A `get` or `head` that finds the artifact counts as `hit`, and one that finds nothing counts as `miss`. A `put` that the bucket accepts counts as `stored`. A request that fails at the bucket counts as `error`, and so does a `put` whose upload stops early. Prometheus shows the counter as `decay_cache_requests_total`. Request rate and latency come from the HTTP spans.

### Configuration

To enable OpenTelemetry export, set the following environment variables:

```shell
# OTLP endpoint (gRPC by default)
export OTEL_EXPORTER_OTLP_ENDPOINT="http://localhost:4317"

# Or use HTTP: "http/protobuf" or "http/json"
export OTEL_EXPORTER_OTLP_PROTOCOL="http/protobuf"
export OTEL_EXPORTER_OTLP_ENDPOINT="http://localhost:4318"

# Optional: override the service name reported to your
# observability platform (defaults to "decay")
export OTEL_SERVICE_NAME="turbo-cache-server"
```

`OTEL_EXPORTER_OTLP_PROTOCOL` accepts `grpc` (the default), `http/protobuf` and `http/json`. `OTEL_EXPORTER_OTLP_TRACES_PROTOCOL` and `OTEL_EXPORTER_OTLP_METRICS_PROTOCOL` override it for one signal. The server logs a warning for any other value and uses `grpc`.

An `https://` endpoint uses TLS for both gRPC and HTTP. The server checks the collector's certificate against the system certificate store. The Docker images include a CA bundle.

For platform-specific configurations:

#### Datadog

```shell
export OTEL_EXPORTER_OTLP_ENDPOINT="https://api.datadoghq.com"
export OTEL_EXPORTER_OTLP_HEADERS="dd-api-key=<your-api-key>"
```

#### Honeycomb

```shell
export OTEL_EXPORTER_OTLP_ENDPOINT="https://api.honeycomb.io"
export OTEL_EXPORTER_OTLP_HEADERS="x-honeycomb-team=<your-api-key>"
```

### Local Development

For local testing, you can use the provided Docker Compose setup that includes RustFS, Jaeger, and Prometheus:

```shell
docker-compose -f docker-compose.otel.yml up
```

This starts:
- **RustFS API**: http://localhost:9000
- **RustFS Console**: http://localhost:9001
- **Jaeger UI**: http://localhost:16686 (trace visualization)
- **Prometheus**: http://localhost:9090 (metrics storage and queries)
- **OpenTelemetry Collector**: Receives and routes telemetry data

Then run your cache server with:

```shell
export OTEL_EXPORTER_OTLP_ENDPOINT="http://localhost:4317"
cargo run
```

Visit Jaeger to see distributed traces and Prometheus to query metrics from your local cache server.

## How does that work?

Turbo Cache Server is a tiny web server written in
[Rust](https://www.rust-lang.org/) that uses any S3-compatible bucket as its
storage layer for the artifacts generated by Turborepo.

### What happens when there is a cache hit?

Here is a diagram showing how the Turbo Cache Server works within our actions
during a cache hit:

```mermaid
sequenceDiagram
    actor A as Developer
    participant B as GitHub
    participant C as GitHub Actions
    participant D as Turbo Cache Server
    participant E as S3 bucket
    A->>+B: Push new commit to GH.<br>Trigger PR Checks.
    B->>+C: Trigger CI pipeline
    C->>+D: turborepo cache server via<br/>"use: turbo-cache-server@4.0.3" action
    Note right of C: Starts a server instance<br/> in the background.
    D-->>-C: Turbo cache server ready
    C->>+D: Turborepo executes task<br/>(e.g. test, build)
    Note right of C: Cache check on the Turbo cache server<br/>for task hash "1wa2dr3"
    D->>+E: Get object with name "1wa2dr3"
    E-->>-D: object "1wa2dr3" exists
    D-->>-C: Cache hit for task "1wa2dr3"
    Note right of C: Replay logs and artifacts<br/>for task
    C->>+D: Post-action: Shutdown Turbo Cache Server
    D-->>-C: Turbo Cache server terminates safely
    C-->>-B: CI pipline complete
    B-->>-A: PR Checks done
```

### What happens when there is a cache miss?

When a cache isn't yet available, the Turbo Cache Server will handle new uploads
and store the artifacts in S3 as you can see in the following diagram:

```mermaid
sequenceDiagram
    actor A as Developer
    participant B as GitHub
    participant C as GitHub Actions
    participant D as Turbo Cache Server
    participant E as S3 bucket
    A->>+B: Push new commit to GH.<br>Trigger PR Checks.
    B->>+C: Trigger CI pipeline
    C->>+D: turborepo cache server via<br/>"use: turbo-cache-server@4.0.3" action
    Note right of C: Starts a server instance<br/> in the background.
    D-->>-C: Turborepo cache server ready
    C->>+D: Turborepo executes build task
    Note right of C: Cache check on the server<br/>for task hash "1wa2dr3"
    D->>+E: Get object with name "1wa2dr3"
    E-->>-D: object "1wa2dr3" DOES NOT exist
    D-->>-C: Cache miss for task "1wa2dr3"
    Note right of C: Turborepo executes task normaly
    C-->>C: Turborepo executes build task
    C->>+D: Turborepo uploads cache artifact<br/>with hash "1wa2dr3"
    D->>+E: Put object with name "1wa2dr3"
    E->>-D: Object stored
    D-->>-C: Cache upload complete
    C->>+D: Post-action: Turbo Cache Server shutdown
    D-->>-C: Turbo Cache server terminates safely
    C-->>-B: CI pipline complete
    B-->>-A: PR Checks done
```

## Development

Turbo Cache Server uses the Rust toolchain in `rust-toolchain.toml`. Rustup reads
that file and installs the pinned toolchain on the first cargo command. To set up
your environment, use the rustup script from the
[Rust docs](https://www.rust-lang.org/learn/get-started):

```shell
curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh
```

Now run the following command to run the web server locally:

```shell
cargo run
```

### Setting up your environment

During local development, you might want to try the Turbo Dev Server locally
against a JS monorepo. As it depends on a S3-compatible service for storing
Turborepo artifacts, we recommend using [RustFS](https://github.com/rustfs/rustfs) with Docker
with the following command:

```shell
docker run -d \
  --name rustfs_container \
  -p 9000:9000 \
  -p 9001:9001 \
  -v $(pwd)/s3_data:/data \
  -v $(pwd)/s3_logs:/logs \
  -e RUSTFS_ACCESS_KEY=rustfsadmin \
  -e RUSTFS_SECRET_KEY=rustfsadmin \
  -e RUSTFS_CONSOLE_ENABLE=true \
  rustfs/rustfs:latest \
  --address :9000 \
  --console-enable \
  --access-key rustfsadmin \
  --secret-key rustfsadmin \
  /data
```

#### Setting up environment variables

Copy the `.env.example` file, rename it to `.env` and add the environment
variables required. As we use RustFS locally, open the
[Web UI](http://localhost:9001), create a bucket, and use `rustfsadmin` for
both `S3_ACCESS_KEY` and `S3_SECRET_KEY` in the `.env` file.

### Tests

To execute the test suite, run:

```shell
cargo test --all-features --locked
```

While running our end-to-end tests, you might run into the following error:

```log
thread 'actix-server worker 9' panicked at /src/index.crates.io-6f17d22bba15001f/actix-server-2.4.0/src/worker.rs:404:34:
called `Result::unwrap()` on an `Err` value: Os { code: 24, kind: Uncategorized, message: "Too many open files" }
thread 'artifacts::list_team_artifacts_test' panicked at tests/e2e/artifacts.rs:81:29:
Failed to request /v8/artifacts
```

This is likely due the the maximum number of open file descriptors defined for
your user. Just run the following command to fix it:

```shell
ulimit -n 1024
```


## Building and releasing

Release builds compile three executables in parallel: static Linux AMD64 and ARM64
on native Linux runners, and macOS ARM64 on an Apple Silicon runner. The Linux
executables are reused for both GitHub downloads and the GHCR images; image
publication only adds the executable and CA certificates to `scratch`.

`Dockerfile` remains a standalone source build. For example:

```sh
docker build -t decay .
# Export just the executable for the Docker builder's native architecture:
docker buildx build --target artifact --output type=local,dest=out .
```

CI reads the Rust version from `rust-toolchain.toml`. CI fails when the
standalone `RUST_VERSION` default in `Dockerfile` differs from it.
Cross-platform source builds need a matching native builder or QEMU; release CI
uses native runners. `Dockerfile.release` is for packaging an already-built
`linux/amd64/decay` and `linux/arm64/decay` context, without compilation.

Linux builds store Cargo Chef's intermediate dependency layers in GHCR under
`ghcr.io/brunojppb/turbo-cache-server:buildcache-amd64` and `:buildcache-arm64`,
using BuildKit's registry cache with `mode=max`. These cache tags remain available
between releases weeks apart, unless explicitly deleted or removed by a cleanup
policy. Keep them excluded from registry cleanup rules. Changing dependencies,
build flags or the Rust toolchain can invalidate cached layers.

The weekly cache warm on `main`, its manual runs, and releases update the cache
using `GITHUB_TOKEN` with
`packages: write`. PR builds restore anonymously from the existing public GHCR
package and never publish caches; fork PRs need no registry credentials. Writes
are serialized per architecture on the same branch. A missing cache causes a
normal cold build, and the first trusted run populates the cache tags.

macOS still uses a separate GitHub Actions Cargo cache; it is subject to GitHub's
seven-day inactivity eviction and may rebuild dependencies after several idle
weeks. GHCR layer caching applies to the Linux Docker builds.

Release images carry `ghcr.io/brunojppb/turbo-cache-server:<version>` for every
release. They carry `:latest` only for a stable version. The release fails
before it pushes any image when the tag already exists.
The macOS download is now `decay-aarch64-apple-darwin`, and the Action bundles
`decay-darwin-arm64`. Intel macOS and the universal download are discontinued;
older release tags remain available for Intel users.

See [the release build analysis](docs/release-build-research.md) for measured
baseline timings, architecture alternatives, caching details, and sources.
