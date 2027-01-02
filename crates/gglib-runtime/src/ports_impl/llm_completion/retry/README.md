# Retry

<!-- module-docs:start -->

Client-side retry for transient upstream failures on the completions request.

The proxy queues a request whose model is not loaded, and answers `503` with a
`Retry-After` header only once that wait outlasts its deadline — see
[admission](crate::process::admission). This module is the caller that honours
it. It covers every in-process consumer at once — the daemon's agent runs and
the benchmark arms both reach the upstream through this one adapter.

Backoff shape is not decided here: it comes from
[`gglib_core::retry`](gglib_core::retry), which the proxy's own `Retry-After`
hint is derived from, so the two ends agree by construction.

# The idempotency window

Retrying is confined to the phase before any response body is read. `classify`
hands a successful response back unread and the caller only then builds the
stream decoder, so a retry can never replay tokens the user has already seen or
re-trigger a tool call. The window closes the instant a 2xx is returned.

Transport failures — refused connection, send timeout — stay terminal, as they
were before this module existed.

# Classification

Three structured signals, with no inspection of human-readable message text at
any point:

1. **The error body's `type`.** The proxy sends `ErrorResponse`, whose `type`
   discriminant is resolved through
   [`is_retryable_error_type`](gglib_core::ports::model_runtime::is_retryable_error_type)
   — the same predicate the IPC surface uses, so HTTP and IPC cannot disagree
   about what is worth retrying, and a new retryable variant needs no change
   here.
2. **The error body's `code`.** A remote turn is fronted by modelpipe, which
   writes the same envelope with no `type` key at all and distinguishes its
   refusals by `code` alone. Only `tunnel_unavailable` is retryable: it means
   the connect side is between tunnels — the laptop moved networks and
   `keep_connected` is dialling — and it heals in seconds. The other two
   gateway refusals report the far machine's model server and are terminal.
   All three are `502`, so the status below cannot separate them.
3. **The HTTP status.** When the adapter targets a llama-server directly the
   body is not ours to interpret, so `503` and `429` alone drive the decision.

Only the third is ranked. The first two are read as a disjunction: either one
naming a retryable condition is enough, so a body carrying a terminal `type`
alongside a retryable `code` would be retried on the `code`. No body written
today carries both, but nothing in the code enforces that. The status decides
alone whenever the body offers neither field — a `500` blob and a bare
`{"error":{"message":…}}` get the same answer, which is the answer the status
gives.

# What a terminal failure says

Classification renders one string for logs, and until now that string was also
the whole of what the caller was told. That is enough for a local upstream and
not enough for a remote one: a laptop whose stored key has gone stale — the
desktop rotated its `proxy_api_key` — got `401 Unauthorized invalid_api_key:
invalid or missing bearer token`, which names no machine and offers no remedy.

So the classified failure carries the upstream's own `code` out beside the
rendered reason, and the door — the gglib endpoint dialled, passed in by
whichever surface chose it, and the only thing here that knows whose endpoint
it is — is offered the chance to say something better before the reason is
used. Today that is only `invalid_api_key`. A paired machine's door makes it a
sentence naming the machine by the name every remote surface shows it by,
saying it is not admitting this device's key, and pointing at a fresh `gglib
remote invite` on it; this machine's door makes it a sentence that names no
pairing and says to send again once a changed key has reached the endpoint.

Both halves of that condition are load-bearing. The code alone is not enough:
gglib's own proxy answers a bad key with the same `invalid_api_key`, and
telling someone to re-pair a machine that is not in the picture is worse than
saying nothing, so with no door the classifier's rendering stands. Being
remote alone is not enough either: a far machine whose model server is down
fails terminally too, and its key is fine. The rendered
sentence carries no status and none of the upstream's own wording, so the
status is written to the log at that point. What the upstream said is not:
an upstream may write the request back into its error.

Any other terminal failure, and one retried until the policy gave up, is the
rendered reason, after the paired machine's name on its door (`studio answered 400 Bad Request …`), so advice such as
`gglib model update <model> --projector` reads as advice for that machine. When
the body wrote a `code`, the error is an `UpstreamRefusal` carrying it, and an
agent run ends with that code when it is one of gglib's own.

<!-- module-docs:end -->
