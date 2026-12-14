import pathlib
import re
import sys
import tomllib


def fail(message):
    print(message, file=sys.stderr)
    sys.exit(1)


root = pathlib.Path(sys.argv[1] if len(sys.argv) > 1 else '.')

try:
    channel = tomllib.loads((root / 'rust-toolchain.toml').read_text())['toolchain']['channel']
except (OSError, tomllib.TOMLDecodeError, KeyError) as error:
    fail(f'rust-toolchain.toml: cannot read toolchain channel ({error!r})')

try:
    matches = re.findall(r'^ARG RUST_VERSION=(\S+)\s*$', (root / 'Dockerfile').read_text(), re.MULTILINE)
except OSError as error:
    fail(f'Dockerfile: cannot read ({error!r})')
if len(matches) != 1:
    fail(f'Dockerfile: expected one "ARG RUST_VERSION=" line, found {len(matches)}')

if matches[0] != channel:
    fail(f'Rust version differs: Dockerfile has {matches[0]}, rust-toolchain.toml has {channel}')
print(f'Rust {channel} matches')
