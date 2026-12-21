# Fake Hub

<!-- module-docs:start -->

A Hub held in memory, for tests of what is asked of it: its
repositories as snapshots, the heads of their files, and the answer to a
search.

What it answers about a repository comes from the snapshot it holds, by
the same code the real client's answer goes through
([`RepoSnapshot::variants`], [`RepoSnapshot::variant_files`]). A
repository it does not hold is not found, as on the Hub.

<!-- module-docs:end -->
