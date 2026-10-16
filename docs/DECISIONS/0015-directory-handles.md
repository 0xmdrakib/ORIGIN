# ADR 0015: scoped filesystem operations through pinned directory handles

Status: provisional, implemented in 0.14. No permanent ownership/effect/runtime decision is implied.

The 0.13 scoped-token prototype still canonicalized a pathname before ambient open. Narrow signatures therefore left a known replacement window. On the same source file task, compare maintained capability-directory operations with a bespoke OS resolver and the original canonical-path baseline.

Select pinned `cap-std = 4.0.3` for scoped operations: it supplies portable directory-relative APIs and keeps platform handle rules in a maintained implementation. This expands the transitive dependency/trust surface; record exact versions and do not equate adoption with a security audit. Writing our own unsafe platform resolver would require substantially more platform review; retain that as an alternative rather than an untested security promise. [Official Dir API](https://docs.rs/cap-std/4.0.3/cap_std/fs/struct.Dir.html).

Keep legacy ambient IO and its explicit-mode denial unchanged. Machine reports require an explicit scoped-boundary tag; diagnostic/execution schemas advance to 0.10, while source/semantic protocols remain stable. Do not introduce new source ownership syntax as a side effect of backend hardening.

Windows executed tests show directory pins persist through delegated copies and revocation until release, and ordinary file handles close on success/failure. Source execution releases temporary tokens on normal return, propagated failure and traps. Unix identity/replacement and symlink tests are present but unexecuted locally. Junction/race, special files, content mutation, cancellation, general streamed handles and dependency security review remain explicit evidence requirements. The [native filesystem rules](../NATIVE_FILESYSTEM.md) describe exact boundaries and resource limits.

Future permanent selection requires owner review of portability, dependency risk, real security tests, lifetime integration and measured cost. This experiment remains replaceable behind the same source API.
