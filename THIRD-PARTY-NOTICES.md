# Third-Party Notices

The parts Karakuri is built from keep their own licenses. Most are MIT or Apache-2.0, and the exact list is in `Cargo.lock` and `karakuri/package-lock.json`. These are the others that end up in the app:

| License | Parts |
| --- | --- |
| MPL-2.0 | `cssparser`, `cssparser-macros`, `dtoa-short`, `option-ext`, `selectors`, unchanged. Their source is on [crates.io](https://crates.io) |
| Unicode-3.0 | The `icu_*` crates and those they use |
| BSD-3-Clause | `alloc-no-stdlib`, `alloc-stdlib`, `subtle` |
| ISC | `rustls-webpki`, `untrusted`, and the [Lucide](https://lucide.dev) icons |
| Zlib | `foldhash`, `zlib-rs` |
| bzip2-1.0.6 | `libbz2-rs-sys` |
| CDLA-Permissive-2.0 | `webpki-roots` |

7z files are read by `sevenz-rust2` (Apache-2.0).
