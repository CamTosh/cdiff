# cdiff

Semantic diff for TypeScript/JavaScript/TSX, Python, Go, Rust, PHP, C, C++, Zig, Java, C#, Swift, Ruby, Bash, JSON, YAML, TOML, Markdown and SQL.

`cdiff` compares two git revisions, or two files, and reports symbol-level
changes instead of a line patch.

```bash
cargo install cdiff
cdiff --staged
cdiff main...HEAD --format toon
```

Full documentation: <https://github.com/CamTosh/cdiff>
