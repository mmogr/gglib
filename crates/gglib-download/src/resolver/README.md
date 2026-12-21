# resolver

<!-- module-docs:start -->

`HuggingFace` file resolution.

This module resolves quantization-specific files from `HuggingFace` repositories
using the `HfClientPort` abstraction.

A request names its variant as `match_variant` reads it: by its label or
its file name exactly, else as the one label, or file name, that holds it
as a token. Where several hold it, `requested_variant` reads the role of
each of those variants from the head of its first file and sets aside a
draft, a helper or a projector: when exactly one model is left, the request
names it (`Q4_K_M` names `UD-Q4_K_M` beside the draft `dflash-X-Q4_K_M`);
otherwise it is refused with every label that holds it. The selector asks it;
it reads no role for a request that names one variant, or none. A rate limit
on one of those reads is the error, not a refusal.

Resolving takes the variant already found, never a label: `resolve_new` the
files a first download brings, and `resolve_update` the files an update of a
model in the library does.

A resolution is a download group: the variant's weights first, in shard
order, then the projector fetched with them when the repository has one (the
largest file whose head says it is one), then an image model's companions,
each from its own repository. The shard count and `is_sharded` describe the
weights alone.

A resolve asks for the repository once, as its snapshot, and every companion
repository once; each file it chooses comes with its size, its SHA-256, its
repository and that repository's commit, and the resolution with the
repository's tags. Every head it reads is read at the snapshot's commit. A
chosen file the Hub gives no SHA-256 for (weights, projector or companion)
refuses the whole resolution before anything is queued: its bytes could not
be checked. A file not chosen, such as a README, needs none.

An image model is known by the head of its first weights file, read before
anything is fetched (`image_companions`). An update goes by the model's
records instead: it takes the projector they name while the repository has it,
with no head read, and the companions they name, each with its recorded bytes,
which keep it as it is. A companion of the recipe's in a role the model has no
file in comes as a first download brings it, and a role linked by hand is left
alone.

<!-- module-docs:end -->
