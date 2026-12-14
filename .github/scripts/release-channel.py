"""Print prerelease=true or prerelease=false. The caller validates the version with set-version.py first."""

import sys

if len(sys.argv) != 2:
    sys.exit('usage: release-channel.py VERSION')

print(f"prerelease={'true' if '-' in sys.argv[1] else 'false'}")
