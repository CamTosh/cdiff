# cdiff

Semantic diff for TypeScript/TSX, Python, Go, Rust, PHP, C, C++, Zig, Java, C# and Swift.

`cdiff` compares two git revisions, or two files, and reports symbol-level
changes instead of a line patch.

```bash
cargo install cdiff
cdiff --staged
cdiff main...HEAD --format toon
```

Full documentation: <https://github.com/CamTosh/cdiff>
