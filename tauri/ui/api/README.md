Typed wrappers of each domain's RPC methods: `ui/api/<domain>.ts`, written by the owner of `crates/dw-<domain>`
(interfaces mirroring the Rust result structs, one function per method calling `call(...)`). Pages import from here.
