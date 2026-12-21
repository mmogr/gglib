# Executor

<!-- module-docs:start -->

Download execution: the layer that actually moves bytes, given a plan.

[`DownloadPlan`] names a repository, the commit the file is fetched at, a
destination directory, one file, and the file's size and SHA-256 at that
commit. [`download_file`] takes it with the address the file's bytes are
read from, which the Hub the download was resolved on gives
(`HfClientPort::file_url`), and says where the verified bytes are: in place
already ([`Landed::Adopted`], or [`Landed::AsRecorded`] for a component that
is as its record has it), or staged beside the destination
([`Landed::Staged`]). One in place comes with its size and modification time
as it was read ([`Seen`]), so the manager can tell later whether it is still
that file. It puts nothing in place: the manager does, for all of
a download's files together. A file at the destination is hashed first, on a
blocking thread with a note on the row, and kept when it hashes to the plan's
SHA-256. Otherwise the native
transport (`native.rs`) fetches it: `reqwest`, over one connection or,
where the plan asks for more, as ranges at once (`ranges.rs`). It needs
nothing installed. The plan's replace guard is asked before a file of other
bytes is fetched again, and its room check before any fetch.

The caller is shown one count for the file. The transport reports readings
(`RawProgress`): bytes of the file on disk, and bytes received from the
network, which are different numbers. On a resume the first is ahead by what
was already there, and with ranges the second runs ahead of the first while
a slow chunk holds the rest. `FileCounter` (`progress.rs`) turns the readings
into the file's [`FileProgress`]:

- `bytes` follows the bytes on disk and never falls. It stops one byte short
  of the size for a file staged, so a bar reaches 100% only once the
  download's files are in place. A file already on disk goes
  straight to it.
- `wire` is the network bytes, and never falls. Bytes found on disk are not
  in it, which is what makes it the number to take a speed from.
- `size` is the size from metadata, or failing that the first one the
  transport reports. A size of 0 is treated as not known.

The native path (`native.rs`) is responsible for:

- **Resumable transfers.** Bytes accumulate in
  `<dest>.<first 16 hex digits of the SHA-256>.part`, every other part of that
  file being removed first, so only a fetch of the same bytes carries a part
  on, whatever commit it is at. A part already as long as the file is hashed
  first, with no request, and answered as it is when it is the file. A
  restart sends `Range: bytes=<n>-` and appends. A `200` answer to a ranged request means the server ignored the
  range, so the partial file is discarded and the transfer starts over. A
  `206` is placed only when its `Content-Range` says it starts at the byte
  asked for, and, when it gives the file's size and the size is known, that
  size; otherwise it is refused. The bytes already on disk are read through
  the hasher before the connection opens, so no answer sits unread while
  they are, and on a blocking thread, never an async one (a 3.85 GiB part
  read on the runtime once left `/health` unanswered for 35 s), with a note
  on the row while it runs; a cancel stops the read between two 1 MiB blocks.
- **A connection that goes quiet.** Each wait on the socket, for headers or
  for the next chunk, is bounded by `STALL_AFTER` (30 s; a parameter of the
  transfer, so tests run it in a second). A quiet connection is dropped and
  the transfer carries on from the bytes on disk over a new one, keeping its
  hash and its count of bytes received, up to `STALL_RECONNECTS` (3) in a row
  with the part getting no further; a connection that takes the part past the
  furthest it has reached starts the count again. Once a download has had
  bytes or a quiet connection, a connection that breaks (a reset) or does not
  open (`CONNECT_TIMEOUT`, 20 s) is lost the same way and counts the same: a
  reset that brought bytes is reconnected at once, and one that brought
  nothing is tried again a quiet time after it began, so a network that is
  down has the reconnects' whole span, about 2 minutes, to come back in. Then
  it fails with `DownloadError::Interrupted`, whose sentence says for how long
  nothing arrived and that trying again carries on from the part. The first
  connection of a download that has had nothing ends the download when it
  fails, spending no reconnects, and its error names the cause (`could not
  connect to <host>: …`).
- **One file, not two spliced.** A digest other than the download's own is
  refused at the walk (below). The first connection's size is kept, and a
  later connection that gives another is of a changed file: the part is
  removed and the file started over, once, with a note on the row.
  Across two runs the part's name and the final check below protect.
- **Checksum verification.** SHA-256 is computed while streaming and compared
  with the plan's, the one the download was resolved with, whatever the
  answer's headers say. A mismatch deletes the part: resuming onto known-bad
  bytes would fail identically forever. An `X-Linked-Etag`, the *only*
  header read for a digest, that names other bytes refuses the transfer at
  the redirect, before a byte is asked of the CDN; one that is absent, or a
  40-hex git hash, is passed over, and the hash of the bytes decides.
- **Redirects followed by hand.** `HuggingFace`'s `resolve/` endpoint answers
  with a 302 that carries `X-Linked-Etag` and points at a CDN. Letting `reqwest`
  follow that automatically discards the hop the digest lives on, leaving only
  the CDN's own `ETag` — which is the Xet *block* hash echoed from the URL path.
  That value is also 64 hex characters, so no shape check can distinguish it from
  a content digest, and comparing a file against it fails **every** download.
  Hence two rules that must stay together: the client is built with
  `redirect::Policy::none()` (see `native::build_client`, which the tests share
  so the two cannot drift), and plain `ETag` is never accepted as a digest.
  A walk that leaves the Hub's origin is made once per download
  (`address.rs`): later connections ask the signed address it found, with no
  token and no wait at the rate-limit gate, and one that answers 401 or 403
  has lapsed and is looked up once more: the lookup is tried once however
  many requests met the lapse, and a request that waited on a lookup that
  found nothing is refused. A redirect that stays on the Hub's origin is
  walked again on every connection.
- **Hugging Face's rate limit.** The `RateLimit` header of each answer from
  the Hub's own origin is noted in the plan's gate, the one the process's Hub
  client keeps. No request goes to the Hub while the allowance the file
  counts against is closed (one to a remembered signed address does not
  wait), and a refusal (429) is waited out and the file asked for again. A
  429 from the CDN is not the Hub's limit: it is reconnected after, as a lost
  connection is. While the Hub's refusal is waited out the row shows
  the wait as `waiting for Hugging Face's rate limit, 2:14`, each second,
  until bytes arrive, and a cancel ends it. A refusal spends no reconnect
  and keeps what the last connection handed on. After five refusals in a
  row with nothing arriving between, the download fails with a 429 whose
  text says Hugging Face kept rate limiting it (`limited.rs`).
- **Atomic publication.** The final path is only ever created by renaming a
  fully verified `.part` file, so a partial transfer can never be mistaken for a
  complete model.

The bytes reach the `.part` file through `part_writer.rs`: one blocking thread
that takes them strictly in order, hashes them and appends them through a 4 MiB
buffer, fed by a queue of at most 32 pieces of at most 1 MiB, and that is
finished on every exit, so what arrived is flushed and the part stays resumable.
`source.rs` decides how each pass fetches, `one_connection.rs` and `ranges.rs`
fetch, and both hand their bytes over through `feed.rs`, which holds the writer
and the counts the row is told.

**Several connections at once** (`ranges.rs`). A `DownloadPlan` carries how
many connections a file may be fetched over: one by default and on the phone,
16 where the daemon and the CLI ask (`DESKTOP_DOWNLOAD_CONNECTIONS`, which the
bootstrap hands the download manager and the upgrade). With more than one,
a pass finds where the file is with the walk that would answer one connection
(`Address::find`): a file the Hub serves itself is read from that answer, and
one on the CDN with more than 32 MiB left after the part is asked for in 8 MiB
ranges of its remembered signed address, 16 under way at once. A finished
chunk waits in memory until every chunk before it is handed to the writer; none
is started 32 or more chunks (twice the connections) past the first not yet
handed over, and the
requests under way are read while a chunk is written, so a slow disk holds new
requests back without being taken for a quiet connection. Each answer must be
a `206` that says exactly the bytes asked, bring exactly that many, and be of
the file the pass started with (a lookup after a lapse can find a changed one,
which starts the file over). A `200` means ranges are not honoured: the rest
of the call goes over one connection, spending no reconnect. A request that
goes quiet or breaks, or that the CDN refuses for now (429) or fails (5xx),
ends the pass as a lost connection does, once the chunks finished and next in
line are written, and the reconnect carries on from the part; any other
refusal ends the download as it does over one connection. The only request
asked again inside a pass is the chunk the writer waits on, once, when every
other chunk is in and it has taken three times the median chunk and at least
2 s; while one of its two requests is under way, the other's failure is
passed over. The row is told the bytes on disk at the in-order front edge and
every byte received.

It is **not** responsible for resolving quantizations to files (`resolver`),
queueing (`queue`), or emitting
[`DownloadEvent`](gglib_core::download::DownloadEvent)s — it reports its
readings to a callback and the caller decides what to do with them.

<!-- module-docs:end -->
