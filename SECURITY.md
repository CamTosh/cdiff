# Security

`cdiff` parses untrusted source code and reads local git repositories. It does
not execute the code it analyzes.

Please report security issues privately to the maintainers rather than opening
a public issue with exploit details.

For the hosted API, do not expose `cdiff-api` directly to the public internet
without authentication, request limits and repository access controls.
