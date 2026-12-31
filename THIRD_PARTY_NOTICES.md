# Third-party notices

The Apache-2.0 license in this repository applies to the original Agent Dashboard work. Third-party software and fonts retain their respective licenses. Claude Code and Codex are external tools. Neither CLI is included in the package.

## Ubuntu package

The .deb installs notices in `/usr/share/doc/agent-dashboard/`.

- `copyright` contains the application license, third-party notices and the component names, versions and license texts collected for this build.
- `COPYRIGHT-library.html` contains the Rust standard library notices from the build toolchain.
- `mpl-source/` contains the corresponding unmodified source archives for the MPL-2.0 crates. Each .crate file is a gzip-compressed tar archive. The checksums are verified against `src-tauri/Cargo.lock`. You may obtain and use these sources under the [Mozilla Public License 2.0](licenses/MPL-2.0.txt).

The packaging script reads the production npm packages and the Rust release dependency tree. See [package-lock.json](package-lock.json) and [Cargo.lock](src-tauri/Cargo.lock) for pinned dependencies. The frontend includes React, React DOM, Scheduler, xterm.js, the fit and search addons, React Markdown, remark-gfm, highlight.js, Mermaid, PDF.js, the Tauri API and JetBrains Mono. JetBrains Mono is distributed under the SIL Open Font License 1.1.

## Supplemental upstream texts

Some crates omit the repository-level license file from their published archive. These copies are tied to the source revisions recorded in the crates.

| Component | License text | Source |
| --- | --- | --- |
| alloc-stdlib 0.3.0 | [BSD-3-Clause](licenses/alloc-stdlib-0.3.0.txt) | [Dropbox](https://github.com/dropbox/rust-alloc-no-stdlib/blob/0a81fd6928ea3b33c8cd484aa4575d50ffb98012/LICENSE) |
| dlopen2 0.8.2 and dlopen2_derive 0.4.3 | [MIT](licenses/dlopen2-0.8.2.txt) | [OpenByteDev](https://github.com/OpenByteDev/dlopen2/blob/cc80e4a0a90d499b677fdf7743699b4b3a43a989/LICENSE) |
| selectors 0.41.0 | [MPL-2.0](licenses/MPL-2.0.txt) | [Crate source](https://docs.rs/crate/selectors/0.41.0/source/lib.rs) |

The MIT license for plist 1.11.0 is included in its archive as `LICENCE`. The packager recognizes both spellings. Ubuntu provides the system libraries and command-line utilities separately.
