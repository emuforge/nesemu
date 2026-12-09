# Releasing

## Each commit to `main`

A push to `main` runs forge's shared checks (`ci.yml`). When they pass, it publishes
a pre-release for that commit, with these files:

- an AppImage, which is the app in one file;
- a `.tar.gz` file, with the same app and the licenses;
- their checksums.

**They are for Linux on x86-64,** with glibc 2.28 or newer. There is no build for
Windows, ARM Linux or musl yet, and none for macOS in pre-releases: a Mac builds that by hand
(below). `nesemu --version` says which commit a build is
from. A pre-release is never the latest release. Stable releases are not made yet.

After CI, forge's report of the build is added to its release, and sent to the
organization's Discord (`report.yml`).

## A build on your machine

```
../forge/release/build-linux.sh .
../forge/release/check-linux.sh nesemu target/release-linux/dist LABEL
```

forge has to be beside this repository. It needs Docker, or Podman with
`CONTAINER_ENGINE=podman`. The files are in `target/release-linux/dist`, and their
label ends with `-local`.

On a Mac:

```
../forge/release/build-macos.sh .                        # Apple silicon
ARCHS="arm64 x86_64" ../forge/release/build-macos.sh .   # one app for Apple silicon and Intel
```

It needs Apple's command line tools and Rust's targets for the Macs it is for. The zip of
`nesemu.app`, for macOS 12 and later, is in `target/release-macos/dist`, signed ad hoc and not
notarized.

## What is published besides builds

- **This documentation,** and the build that **Nightly** goes to on nesemu's page, are on
  emuforge.org after the site's next build. It is made on
  a timer, and nothing has to be done for it.
- **Compatibility results** are published by a person, after a sweep whose pictures
  were looked at
  ([publish results](https://github.com/emuforge/harness/blob/main/guides/playbooks/publish-results.md)).

Nothing that was published is deleted, and `main` only moves forward: results name
the commit that they are from.
