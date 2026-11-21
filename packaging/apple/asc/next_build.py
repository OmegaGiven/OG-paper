#!/usr/bin/env python3
# This Source Code Form is subject to the terms of the Mozilla Public
# License, v. 2.0. If a copy of the MPL was not distributed with this
# file, You can obtain one at https://mozilla.org/MPL/2.0/.
"""Print the build number (CFBundleVersion) for OG Paper: our Android
versionCode for the commit being built, the same number the vault APK of
that commit carries (scripts/publish-android-vault.sh): with N = the commit
count, version 0.(2 + N / 250).(N % 250) and versionCode
1 << 24 | major << 16 | minor << 8 | patch (0.2.237 is 16777965). So App
Store build B = our release with versionCode B.

It must be above the highest build App Store Connect has, on any platform
(Apple refuses a lower one); otherwise this fails rather than fall back to
highest + 1, which would no longer name one of our versions. Reads only.
Needs ASC_KEY, ASC_KEY_ID, ASC_ISSUER and the full git history (checkout
with fetch-depth 0). `next_build.py --code` prints the versionCode only (no
App Store Connect call)."""

import subprocess
import sys


def version_name(count):
    """scripts/publish-android-vault.sh: name="0.$((2 + count / 250)).$((count % 250))"."""
    return f"0.{2 + count // 250}.{count % 250}"


def version_code(count):
    """ndk-build VersionCode::to_code(1) of version_name(count), as cargo-apk sets it."""
    major, minor, patch = (int(x) for x in version_name(count).split("."))
    return 1 << 24 | major << 16 | minor << 8 | patch


def commit_count():
    out = subprocess.run(["git", "rev-list", "--count", "HEAD"], capture_output=True, text=True)
    if out.returncode != 0:
        sys.exit(f"git rev-list --count HEAD failed: {out.stderr.strip()}")
    if subprocess.run(["git", "rev-parse", "--is-shallow-repository"], capture_output=True,
                      text=True).stdout.strip() == "true":
        sys.exit("shallow checkout: the commit count would be wrong (actions/checkout needs fetch-depth: 0)")
    return int(out.stdout)


def pick_build(code, highest):
    if code <= highest:
        sys.exit(f"!! build number {code} (our versionCode) is not above App Store Connect's highest "
                 f"build {highest}. Apple refuses it, and highest + 1 would no longer equal a versionCode: "
                 f"build from a newer commit (or find out why App Store Connect has a higher build).")
    return code


def highest_build():
    from status import BUNDLE, get

    apps = get("/v1/apps", **{"filter[bundleId]": BUNDLE})
    if not apps.get("data"):
        sys.exit(f"no app with bundle id {BUNDLE}: {apps}")
    aid = apps["data"][0]["id"]
    top = 0
    # Apps here have far fewer than 200 builds (the API's page limit).
    builds = get("/v1/builds", **{"filter[app]": aid, "limit": 200, "fields[builds]": "version"})
    if "error" in builds:
        sys.exit(f"builds: {builds}")
    for b in builds.get("data", []):
        try:
            top = max(top, int(b["attributes"]["version"].split(".")[0]))
        except ValueError:
            pass
    return top


def main():
    count = commit_count()
    code = version_code(count)
    if sys.argv[1:] == ["--code"]:
        print(code)
        return
    top = highest_build()
    print(f"commit count {count}: version {version_name(count)}, versionCode {code}; "
          f"App Store Connect's highest build {top}", file=sys.stderr)
    print(pick_build(code, top))


if __name__ == "__main__":
    main()
