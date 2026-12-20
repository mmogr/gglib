# services

<!-- module-docs:start -->

Core services - the application's business logic layer.

This module contains high-level service abstractions that mediate
between ports (trait interfaces) and domain logic. Services reach
infrastructure through ports and don't know about concrete
implementations; model verification and the catalog's shard sizing read
model files on disk directly, and `model_files_removal` says which of them an
update, or a phone's removal, may delete, deletes it and removes the folders
that empties. Whether two paths are one file is the file system's to say
(`same_file`).

<!-- module-docs:end -->
