# Requests for the public rooms core

This feature lives outside the core. It uses the signed line, computed ID, judge and expiry functions. No tables allocated. No upstream files modified.

- Please expose a domain-separated binary body or explicitly reserved substream with a protocol identifier in the signed statement. The current independent carrier puts the full scope digest and a hex encoding of up to 960 payload bytes in a signed line. Its room name is synthetic. It uses a fresh disposable channel identity, never a Chat account seed, and never delivers these lines to a text room.
- The production host needs a scoped open, publish, receive and close path via the authenticated Supervisor caller, with authoritative membership, approved stream settings and pinned signing keys. Do not hand the requesting page a Chat signing key or peer socket.
- Please expose the core's complete work checker and issuance interface for those scopes. The adapter rejects nonzero work policies until the core can check them. It does not use the recovered worker.
- Please expose held-room insertion, repair and invalidation per scope when ready. The current host has bounded independent in-memory history and short catch-up. No background authority or durable storage is assumed.
