# Schema

`openrpc.json` is the whole API as an OpenRPC document, generated from the types
in `nerdr-core-protocol`. A test fails when it is out of date. Regenerate it
after changing a type or adding a method, and after merging a branch that did:

```
NERDR_CORE_UPDATE_SCHEMA=1 cargo test -p nerdr-core-protocol
```

`released.openrpc.json` is the API as last released, and starts empty. A test
fails on any change that would break a client of it: a removed method, param or
result field, a new required input, an input that accepts less, or an answer
that can carry a new kind of value or loses its type. `scripts/release.sh` copies
`openrpc.json` over it.
