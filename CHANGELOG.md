# Changelog

## [0.44.1](https://github.com/mmogr/gglib/compare/v0.44.0...v0.44.1) (2027-01-02)


### What it stopped getting wrong

* **cli:** a copy's label, the trips log and the benchmark export say which build they are about ([#2473](https://github.com/mmogr/gglib/issues/2473)) ([27c6730](https://github.com/mmogr/gglib/commit/27c673091a341ccc23222eae03f946750fe1cc57))

## [0.44.0](https://github.com/mmogr/gglib/compare/v0.43.1-rc.3...v0.44.0) (2027-01-01)


### ⚠ BREAKING CHANGES

* **daemon:** a conversation created over the API without a title has an empty one, not "New Conversation", and the terminal's chats are no longer titled by their date. POST /api/chat is gone; POST /v1/gglib/titles on the endpoint is where a title is asked for. `gglib config set title-generation-prompt` is refused as an unknown setting, and `titleGenerationPrompt` is not in the settings the daemon answers with.

### What gglib now does

* **daemon:** the daemon names a chat when its first reply ends, and the title prompt setting is gone ([#2461](https://github.com/mmogr/gglib/issues/2461)) ([cb820b8](https://github.com/mmogr/gglib/commit/cb820b8295905155b520bd152fb6c6dfba89f4c2))
* **proxy:** a chat's title is asked for at /v1/gglib/titles ([#2460](https://github.com/mmogr/gglib/issues/2460)) ([a45650d](https://github.com/mmogr/gglib/commit/a45650dea3833907fda365f0f055d04b488d4dbb))


### Internal

* **deps:** bump the npm-compatible group with 2 updates ([#2469](https://github.com/mmogr/gglib/issues/2469)) ([7359db0](https://github.com/mmogr/gglib/commit/7359db0af8e7c0dc8fe9efdbb967afd3d4181d66))
* **deps:** bump typescript-eslint ([#2468](https://github.com/mmogr/gglib/issues/2468)) ([e134b90](https://github.com/mmogr/gglib/commit/e134b90a32354587dbe12caf609e091f82c7c194))
* **release:** merging the release PR ships the version, and candidates, Promote, the stable branch and maintenance lines are gone ([#2467](https://github.com/mmogr/gglib/issues/2467)) ([c1b729f](https://github.com/mmogr/gglib/commit/c1b729f61a698581d9b0e1b04d895ac6ed6649d8))

## [0.43.1-rc.3](https://github.com/mmogr/gglib/compare/v0.43.1-rc.2...v0.43.1-rc.3) (2026-12-31)


### Internal

* **deps:** bump the npm_and_yarn group across 1 directory with 2 updates ([#2456](https://github.com/mmogr/gglib/issues/2456)) ([04b665a](https://github.com/mmogr/gglib/commit/04b665acc99ad1bbfbf4b93b407681dbfdd5293e))
* **deps:** bump the npm-security group across 1 directory with 2 updates ([#2457](https://github.com/mmogr/gglib/issues/2457)) ([0a92df0](https://github.com/mmogr/gglib/commit/0a92df08a5b38bcc51d8569d49aed01a74a55910))

## [0.43.1-rc.2](https://github.com/mmogr/gglib/compare/v0.43.1-rc.1...v0.43.1-rc.2) (2026-12-30)


### Internal

* **deps:** bump the cargo-compatible group with 20 updates ([#2450](https://github.com/mmogr/gglib/issues/2450)) ([b330f06](https://github.com/mmogr/gglib/commit/b330f06417ca9e99c0df832e63806abe1eede085))
* **deps:** bump the eslint group with 2 updates ([#2454](https://github.com/mmogr/gglib/issues/2454)) ([96b31bb](https://github.com/mmogr/gglib/commit/96b31bba1b3ea4ec74b107f8e92e3c78d2b584a1))
* **deps:** bump the npm-compatible group with 4 updates ([#2455](https://github.com/mmogr/gglib/issues/2455)) ([b49679b](https://github.com/mmogr/gglib/commit/b49679b5ffe1697847087b223dfd60a37a775592))
* **deps:** move stable-diffusion.cpp's pin from master-1288-addada6 to master-1300-43c763e ([#2449](https://github.com/mmogr/gglib/issues/2449)) ([07aa811](https://github.com/mmogr/gglib/commit/07aa8115b14fa71d33ef4f6a5361919c2bfe4af5))
* the engine trial draws with one image model of each family ([#2453](https://github.com/mmogr/gglib/issues/2453)) ([06ba693](https://github.com/mmogr/gglib/commit/06ba693bd1625b80e414f3ed258ae46d8825dd2d))

## [0.43.1-rc.1](https://github.com/mmogr/gglib/compare/v0.43.0-rc.2...v0.43.1-rc.1) (2026-12-27)


### Internal

* a bump names every flag and route its engine added ([#2447](https://github.com/mmogr/gglib/issues/2447)) ([eb0aa7f](https://github.com/mmogr/gglib/commit/eb0aa7fa2f690883f8a07df379f51c6397e96cdf))
* **deps:** move stable-diffusion.cpp's pin from master-1176-c4adf9c to master-1288-addada6 ([#2439](https://github.com/mmogr/gglib/issues/2439)) ([3d61488](https://github.com/mmogr/gglib/commit/3d61488183eb056490df77f0195f4d9cd5a065e7))
* the engine trial runs for llama.cpp ([#2445](https://github.com/mmogr/gglib/issues/2445)) ([5efdb98](https://github.com/mmogr/gglib/commit/5efdb98995dfd4d52d5d34442fa9989f152c76c2))
* the engine trial runs itself, for stable-diffusion.cpp ([#2444](https://github.com/mmogr/gglib/issues/2444)) ([8c2daa6](https://github.com/mmogr/gglib/commit/8c2daa602702a4fae9cd0143054661f3879b33e3))

## [0.43.0-rc.2](https://github.com/mmogr/gglib/compare/v0.43.0-rc.1...v0.43.0-rc.2) (2026-12-26)


### What gglib now does

* **engine-pins:** a run by hand can name the release to propose ([#2434](https://github.com/mmogr/gglib/issues/2434)) ([4f545a8](https://github.com/mmogr/gglib/commit/4f545a87d2de44969d97b535fe8b620724a47847))


### What it stopped getting wrong

* **runtime:** an Intel Mac builds llama.cpp from source, since llama.cpp's releases no longer have a build for it ([3b8c04f](https://github.com/mmogr/gglib/commit/3b8c04fcfd32eee4346fd2d0f7df45025f300392))


### Internal

* **deps:** bump @types/react from 19.3.3 to 19.3.4 in the react group ([#2430](https://github.com/mmogr/gglib/issues/2430)) ([fd5e90a](https://github.com/mmogr/gglib/commit/fd5e90af69c91d6f0125affe4ed3cd67a61c325d))
* **deps:** bump css-what ([#2435](https://github.com/mmogr/gglib/issues/2435)) ([8139517](https://github.com/mmogr/gglib/commit/8139517dbb3b6371e62e5462badfc531f495122e))
* **deps:** bump release-please in /scripts/release-please ([#2437](https://github.com/mmogr/gglib/issues/2437)) ([31300a1](https://github.com/mmogr/gglib/commit/31300a1a65b75d0663baabffed7739031624ba7a))
* **deps:** bump taiki-e/install-action ([#2438](https://github.com/mmogr/gglib/issues/2438)) ([da785d4](https://github.com/mmogr/gglib/commit/da785d43c51dfe3ff0b52327dbbed0ca1110a195))
* **deps:** bump the cargo-compatible group across 1 directory with 38 updates ([#2428](https://github.com/mmogr/gglib/issues/2428)) ([e25c612](https://github.com/mmogr/gglib/commit/e25c612642d5f675d506b901d692ea5371ecdba2))
* **deps:** bump the npm-compatible group with 6 updates ([#2432](https://github.com/mmogr/gglib/issues/2432)) ([5b7161f](https://github.com/mmogr/gglib/commit/5b7161fa32b13918350a98f8dcb0c62882cbe340))
* **deps:** bump typescript-eslint ([#2431](https://github.com/mmogr/gglib/issues/2431)) ([9f77c65](https://github.com/mmogr/gglib/commit/9f77c65eec1e531252bc3cc4d327748aa9f2fbad))
* **deps:** move llama.cpp's pin from b12977 to b13642 ([3b8c04f](https://github.com/mmogr/gglib/commit/3b8c04fcfd32eee4346fd2d0f7df45025f300392))

## [0.43.0-rc.1](https://github.com/mmogr/gglib/compare/v0.42.1-rc.1...v0.43.0-rc.1) (2026-12-21)


### ⚠ BREAKING CHANGES

* **download:** `gglib model repair` and `POST /api/models/{id}/repair` are removed: `gglib model upgrade` puts a changed, missing or damaged file right. `POST /api/models/{id}/upgrade` always answers a download's id, and the upgrade downloads with the `HF_TOKEN` of gglib's service. `damage` in the file-check report is a string or null. A repository that needs a token answers 403 with the type `hub_token_required`, and a missing repository or variant 404. A library of schema generation 14 is not opened.
* **core:** a library of schema generation 12 or 13 is not opened. `GET /api/models/{id}/upgrade-check` is removed; `GET /api/models/{id}/updates` answers the one check (`model_id`, `up_to_date`, `changes`, `line`), and 409 for a model that is not from the Hub; `POST /api/models/{id}/upgrade` answers only the download's id. `gglib model inspect --json` and the model detail routes lose `hf_commit_sha`, `revision`, `hf_filename`, `download_date` and `last_update_check`. `gglib model update --quantization` is refused for a model from the Hub, the file-check verdict `unverifiable` is gone, and a model row whose `added_at`, expert counts, `file_type`, `tags` or `metadata` do not decode is an error.
* **download:** a library of schema generation 12 is not opened. A part left by an earlier build is not carried on from, and a file on disk is kept only when it hashes to the SHA-256 Hugging Face lists for it. The Hub port's `read_head`, `read_range` and `fetch_generation_config` take a revision, the download phase `finalizing` and the file health `no_oid` are gone, and a download that names a repository that does not exist or a label no variant has fails with a not-found error and a new sentence, the route's status code unchanged.
* **hf:** the Hub port (`HfClientPort`) loses `list_quantizations`, `list_gguf_files`, `get_quantization_files`, `get_commit_sha`, `get_model_info` and `file_at`; `snapshot` answers each. A model file Hugging Face gives no SHA-256 for is refused, with a sentence naming it, and is not downloaded.
* **db:** gglib no longer opens a library an earlier gglib made. It refuses it, names the file, changes nothing in it and says how to start a new one: quit the desktop app, run `gglib daemon stop`, then move `gglib.db` aside with `gglib.db-wal` and `gglib.db-shm`. A new library has no chats, settings, tool servers, paired devices or benchmark history from the old one; the model files are not touched and are added again. The phone library sets the older library aside as `gglib.db.old` and makes a new one. The `database_backup` line of `gglib config paths` is gone, and `gglib_db::setup_database` takes only the path.

### What gglib now does

* **core:** one answer to "is there an update" ([3e5d2f2](https://github.com/mmogr/gglib/commit/3e5d2f2a6db0076036d3a02e00cbbb927ad7a975))
* **download:** a download is one revision, and every byte is checked ([3e92900](https://github.com/mmogr/gglib/commit/3e92900f3567ee59f7e67b3a7a1ad00b8d5f08d3))
* **download:** one way to bring a model's files up to date ([6d172d9](https://github.com/mmogr/gglib/commit/6d172d9b6de434c0630df81c59dfe76a6cead3d6))


### Internal

* **db:** a library is made from one schema, and an older one is refused ([03ae34c](https://github.com/mmogr/gglib/commit/03ae34cb016f7a06efef0b3c8735fd7c033fb75c))
* **deps:** bump taiki-e/install-action ([#2418](https://github.com/mmogr/gglib/issues/2418)) ([2c92c88](https://github.com/mmogr/gglib/commit/2c92c88cc5d65ac605e7721547fac19c3faa92a5))
* **deps:** bump the npm-compatible group with 4 updates ([#2416](https://github.com/mmogr/gglib/issues/2416)) ([8c5077b](https://github.com/mmogr/gglib/commit/8c5077bd2865293d23043bd4a150d7aea9b4e3aa))
* **hf:** a repository is asked for once, as a snapshot ([24589cd](https://github.com/mmogr/gglib/commit/24589cdcc94cbaefa17675bce65b8e190fdfdece))

## [0.42.1-rc.1](https://github.com/mmogr/gglib/compare/v0.42.0-rc.2...v0.42.1-rc.1) (2026-12-14)


### What it stopped getting wrong

* **ci:** a source no package comes from does not fail a job's system packages ([#2415](https://github.com/mmogr/gglib/issues/2415)) ([61a2e84](https://github.com/mmogr/gglib/commit/61a2e84fb52611d20cae48fc07c5cde6b30e7dd6)), refs [#2414](https://github.com/mmogr/gglib/issues/2414)


### Internal

* **deps:** bump the cargo-compatible group across 1 directory with 16 updates ([#2412](https://github.com/mmogr/gglib/issues/2412)) ([d735f3b](https://github.com/mmogr/gglib/commit/d735f3b003c0777499255531d97f1d1e2edbbdf9))
* **deps:** sysinfo moves to 0.40, and the older windows crates leave the lockfile ([#2411](https://github.com/mmogr/gglib/issues/2411)) ([1e28f11](https://github.com/mmogr/gglib/commit/1e28f11294a0148bed528d0ab5edc66fe00742c7)), refs [#2410](https://github.com/mmogr/gglib/issues/2410)

## [0.42.0-rc.2](https://github.com/mmogr/gglib/compare/v0.42.0-rc.1...v0.42.0-rc.2) (2026-12-13)


### What it stopped getting wrong

* **core:** a label drops the prefix most models' names share ([#2405](https://github.com/mmogr/gglib/issues/2405)) ([1498cac](https://github.com/mmogr/gglib/commit/1498cac8f81ada891142d9b599d7495d62890455))
* **download:** a request a model and a helper both hold names the model ([#2407](https://github.com/mmogr/gglib/issues/2407)) ([e8188cf](https://github.com/mmogr/gglib/commit/e8188cffdeae8cdff58374fcc915d844e78b0e0b))
* **gguf:** an MTP head in a file of its own is a helper ([#2404](https://github.com/mmogr/gglib/issues/2404)) ([9d571d0](https://github.com/mmogr/gglib/commit/9d571d0e2eb7ae0ecbea03756e2587f472ba37f0))
* **gui:** a size stays on one line in Pick a size ([#2403](https://github.com/mmogr/gglib/issues/2403)) ([2090597](https://github.com/mmogr/gglib/commit/2090597f08c76bbfc0f7150cc4090cc38207a8a2))


### Documentation

* **assets:** every picture is retaken from 0.42.0-rc.1, and the recorder refuses one that shows its machine ([#2393](https://github.com/mmogr/gglib/issues/2393)) ([0f4ca6a](https://github.com/mmogr/gglib/commit/0f4ca6aeb4bafe6b3cd0384798cb49b36ac2b489)), refs [#2392](https://github.com/mmogr/gglib/issues/2392)
* **cli:** every output block is recorded again, and says how old it is ([#2397](https://github.com/mmogr/gglib/issues/2397)) ([1320a57](https://github.com/mmogr/gglib/commit/1320a57f1db904085cbea659b53c62a261d5d2b8))


### Internal

* **deps:** move stable-diffusion.cpp's pin from master-1141-e637c7b to master-1176-c4adf9c ([#2364](https://github.com/mmogr/gglib/issues/2364)) ([eaa783c](https://github.com/mmogr/gglib/commit/eaa783cd4fac154ca8800796a1ce1400e3e48ef9))

## [0.42.0-rc.1](https://github.com/mmogr/gglib/compare/v0.41.4-rc.1...v0.42.0-rc.1) (2026-12-13)


### ⚠ BREAKING CHANGES

* **downloads:** `gglib config fast-downloads` (with `status`, `enable`, `disable` and `prompt`) is no longer a command, and `GGLIB_FAST_DOWNLOADS` and `GGLIB_PYTHON` are no longer read: gglib fetches a large file as parallel ranges itself, as fast as the accelerator was, with nothing to set up. The daemon routes `POST /api/config/system/setup-python` and `POST /api/config/system/disable-fast-downloads` are gone, and `check-deps` no longer lists `python3`. What the accelerator left behind can be deleted by hand: `.python/gglib-hf-xet` (or `.conda/gglib-hf-xet` on an older install) and `.gglib-runtime/python` in gglib's data folder, and the `.cache/huggingface` folders inside model folders. Hugging Face's own chunk cache, `~/.cache/huggingface/xet`, was filled by the accelerator too and is shared with their other tools.

### Internal

* **daemon:** the daemon no longer sets up Python for downloads ([#2386](https://github.com/mmogr/gglib/issues/2386)) ([4f026d4](https://github.com/mmogr/gglib/commit/4f026d4dd08b3f5c517d3d07752650f5f603f284))
* **deps:** bump taiki-e/install-action ([#2380](https://github.com/mmogr/gglib/issues/2380)) ([1da5560](https://github.com/mmogr/gglib/commit/1da556008ab0bac8f97b75576552af788d898dc6))
* **deps:** bump the cargo-compatible group with 13 updates ([#2390](https://github.com/mmogr/gglib/issues/2390)) ([49a5f2b](https://github.com/mmogr/gglib/commit/49a5f2bceff31ecf68fe427bfd40aae56186a7f0))
* **deps:** bump the npm-compatible group with 6 updates ([#2389](https://github.com/mmogr/gglib/issues/2389)) ([3ba6a8d](https://github.com/mmogr/gglib/commit/3ba6a8d83afc4eff53da8abc21a8433c5d5871b7))
* **deps:** bump typescript-eslint ([#2388](https://github.com/mmogr/gglib/issues/2388)) ([46a492b](https://github.com/mmogr/gglib/commit/46a492b1a9484d853966e78a06b328c3983be748))
* **downloads:** the notice callback lives with the downloader's progress types ([#2383](https://github.com/mmogr/gglib/issues/2383)) ([fed2971](https://github.com/mmogr/gglib/commit/fed2971ac8af4d6494dfb4b3b72fa563734d8ad9))
* **downloads:** the Python download accelerator is gone ([#2387](https://github.com/mmogr/gglib/issues/2387)) ([e2b416e](https://github.com/mmogr/gglib/commit/e2b416e0a40ca20f1d3e21f3584c88f9603a11f7))
* **gui:** the window no longer offers faster downloads ([#2384](https://github.com/mmogr/gglib/issues/2384)) ([dd70269](https://github.com/mmogr/gglib/commit/dd70269e751121f9084bc6cc4fe17878553dff18))

## [0.41.4-rc.1](https://github.com/mmogr/gglib/compare/v0.41.3-rc.1...v0.41.4-rc.1) (2026-12-12)


### What got faster

* **downloads:** fetch a large file as ranges at once, written in order ([#2378](https://github.com/mmogr/gglib/issues/2378)) ([3b1aeac](https://github.com/mmogr/gglib/commit/3b1aeac189ffbe6bbed9fa42ba3a90be9f14ea53))
* **downloads:** the window is twice the connections, so one slow chunk does not idle the rest ([#2381](https://github.com/mmogr/gglib/issues/2381)) ([395409e](https://github.com/mmogr/gglib/commit/395409ef35d90003a64b6db8e3c5347e29a8f667))


### Internal

* **downloads:** a stand-in Hub and CDN for the downloader's tests ([#2374](https://github.com/mmogr/gglib/issues/2374)) ([a4e67c1](https://github.com/mmogr/gglib/commit/a4e67c1a48dc4876bf3563b9525cbae6278be93c))
* **downloads:** one in-order writer for the .part file ([#2375](https://github.com/mmogr/gglib/issues/2375)) ([8c1089b](https://github.com/mmogr/gglib/commit/8c1089bcae1907c8823a9ad11529a64b10e6be3d))
* **downloads:** the signed address is asked for once ([#2377](https://github.com/mmogr/gglib/issues/2377)) ([ec70bb5](https://github.com/mmogr/gglib/commit/ec70bb523cb4b0805f80264c96b5360db80def35))

## [0.41.3-rc.1](https://github.com/mmogr/gglib/compare/v0.41.2-rc.1...v0.41.3-rc.1) (2026-12-06)


### What it stopped getting wrong

* **tauri:** the npm Tauri packages go back to 2.12, and each pair is held to its minor ([#2361](https://github.com/mmogr/gglib/issues/2361)) ([9e1f508](https://github.com/mmogr/gglib/commit/9e1f5083f67ee508ad355ee9c826695b0c4ad96a))


### Internal

* **enforce:** a Tauri crate and its npm twin on different minors fail a PR ([#2363](https://github.com/mmogr/gglib/issues/2363)) ([ab44621](https://github.com/mmogr/gglib/commit/ab44621e573b45973118d92534e8aea2aad33a13))
* **release:** a Release run is named for its tag, and its page says what it builds and what it attached ([#2358](https://github.com/mmogr/gglib/issues/2358)) ([8ee2f96](https://github.com/mmogr/gglib/commit/8ee2f96ddfbf8292154d3ea3f3024eb572b387ed))

## [0.41.2-rc.1](https://github.com/mmogr/gglib/compare/v0.41.1-rc.2...v0.41.2-rc.1) (2026-12-06)


### Internal

* **deps:** bump the cargo and npm dependencies to the newest versions their ranges allow ([#2355](https://github.com/mmogr/gglib/issues/2355)) ([6639ea5](https://github.com/mmogr/gglib/commit/6639ea534c8f59748cc453482df3097d96c8608b))

## [0.41.1-rc.2](https://github.com/mmogr/gglib/compare/v0.41.1-rc.1...v0.41.1-rc.2) (2026-12-05)


### Internal

* **deps:** bump glob ([#2345](https://github.com/mmogr/gglib/issues/2345)) ([ff82504](https://github.com/mmogr/gglib/commit/ff8250400e4a5f9a5c7dd0aae18d87fbb02d8a6d))
* **deps:** bump globals from 17.14.0 to 17.15.0 in the eslint group ([#2346](https://github.com/mmogr/gglib/issues/2346)) ([84d21e8](https://github.com/mmogr/gglib/commit/84d21e8cf0780d4cf6bca05db4f0dd2eddf462d4))
* **deps:** bump taiki-e/install-action ([#2349](https://github.com/mmogr/gglib/issues/2349)) ([9769eeb](https://github.com/mmogr/gglib/commit/9769eeb3d31bd4b365e5aac4980d3c4a5ec04672))
* **deps:** bump the cargo-compatible group across 1 directory with 14 updates ([#2351](https://github.com/mmogr/gglib/issues/2351)) ([20763f4](https://github.com/mmogr/gglib/commit/20763f4d91ad3ce21f437bad185b908e986bb7f5))
* **deps:** bump the npm-compatible group with 5 updates ([#2348](https://github.com/mmogr/gglib/issues/2348)) ([35c6509](https://github.com/mmogr/gglib/commit/35c650993b474e593b2b3443ca8c8cffb9818004))
* **deps:** minimatch 11.0.10 in the root lockfile, past GHSA-3924-r96c-gp9w ([#2343](https://github.com/mmogr/gglib/issues/2343)) ([1af172b](https://github.com/mmogr/gglib/commit/1af172bdf12deb73d030d74c25b8d31cedba780b))
* **deps:** the release-please CLI is pinned under scripts/, where Dependabot can open a pull request ([#2342](https://github.com/mmogr/gglib/issues/2342)) ([2ce85c5](https://github.com/mmogr/gglib/commit/2ce85c57f5ed6aa8b091cea62fdc4f837d902026))
* **deps:** the release-please CLI resolves minimatch 11.0.10, past GHSA-3924-r96c-gp9w ([#2352](https://github.com/mmogr/gglib/issues/2352)) ([caf8d68](https://github.com/mmogr/gglib/commit/caf8d68daab443fa80671a9ad8a9c93b8dccf1d5))
* **proxy:** the marker tests build their header values by bytes ([#2354](https://github.com/mmogr/gglib/issues/2354)) ([ee6db01](https://github.com/mmogr/gglib/commit/ee6db01fed833851606c02dffd8d1696f0f3f05e))

## [0.41.1-rc.1](https://github.com/mmogr/gglib/compare/v0.41.0-rc.8...v0.41.1-rc.1) (2026-12-05)


### Internal

* **deps:** move llama.cpp's pin from b12774 to b12977 ([#2339](https://github.com/mmogr/gglib/issues/2339)) ([7969f35](https://github.com/mmogr/gglib/commit/7969f354e06dc26154e60ab277ff556717c9539d))

## [0.41.0-rc.8](https://github.com/mmogr/gglib/compare/v0.41.0-rc.7...v0.41.0-rc.8) (2026-12-04)


### What it stopped getting wrong

* **ci:** a compile error in the Rust test jobs reaches the log ([#2327](https://github.com/mmogr/gglib/issues/2327)) ([cd0a2bd](https://github.com/mmogr/gglib/commit/cd0a2bd0bf755c4bb9e527a7f1b65772c8fe186d))
* **ci:** a test binary is read wherever cargo puts it, and a line that is not read fails the run ([#2333](https://github.com/mmogr/gglib/issues/2333)) ([7b19289](https://github.com/mmogr/gglib/commit/7b192891a33a7c63381d2acc148aa4e5d8205f15))
* **core:** a chat template with a generation tag compiles in the in-process engine ([#2320](https://github.com/mmogr/gglib/issues/2320)) ([027a966](https://github.com/mmogr/gglib/commit/027a9665c9e942e15499e95f992ab98f46391681)), closes [#2312](https://github.com/mmogr/gglib/issues/2312)
* **proxy:** the endpoint names a missing file's model, where it sent the file's full path ([#2319](https://github.com/mmogr/gglib/issues/2319)) ([bbf5646](https://github.com/mmogr/gglib/commit/bbf5646523d4745e80b7d567bef63c4f4792f3ab)), closes [#2314](https://github.com/mmogr/gglib/issues/2314)


### Documentation

* **adr:** ADR 0007's log records "none" alone on Inkling-2-Mini and gpt-oss-20b, and the docs say Inkling 2's thinking cannot be turned off ([#2318](https://github.com/mmogr/gglib/issues/2318)) ([220dbb3](https://github.com/mmogr/gglib/commit/220dbb30be568764c8cdec66beb8d980443320f0))


### Internal

* **gates:** a failed boundary, architecture or bindings check leaves an annotation ([#2331](https://github.com/mmogr/gglib/issues/2331)) ([2862a76](https://github.com/mmogr/gglib/commit/2862a76c3647d4664b1e52e118f31f0fbc97c68f))
* **release:** a release run says what it did on its own page ([#2330](https://github.com/mmogr/gglib/issues/2330)) ([71c47f0](https://github.com/mmogr/gglib/commit/71c47f01676f470d8dfe74e359ec64e7baaaff4a))
* **release:** the App token steps take the App's Client ID from a variable ([#2328](https://github.com/mmogr/gglib/issues/2328)) ([2b7bad4](https://github.com/mmogr/gglib/commit/2b7bad4af47b85c1eeb1a6971eeb7668d819a896))
* **summary:** a change to the crate graph is drawn on the run's page ([#2336](https://github.com/mmogr/gglib/issues/2336)) ([684ac7f](https://github.com/mmogr/gglib/commit/684ac7f863eabec8c2883e752c9ae883008c6bb3))
* **summary:** a clippy finding is annotated on its line and listed on the run's page ([#2337](https://github.com/mmogr/gglib/issues/2337)) ([5d4425e](https://github.com/mmogr/gglib/commit/5d4425ef0b1abb3bfaaca49ee7930f863f3bab8a))
* **summary:** a run's page says what its jobs found ([#2329](https://github.com/mmogr/gglib/issues/2329)) ([5282e80](https://github.com/mmogr/gglib/commit/5282e80ab116be7361c001c9efa80ccf24f5c172))

## [0.41.0-rc.7](https://github.com/mmogr/gglib/compare/v0.41.0-rc.6...v0.41.0-rc.7) (2026-12-03)


### What gglib now does

* **core:** the phone engine hands "none" to a template that lists it, where it never handed it on ([#2310](https://github.com/mmogr/gglib/issues/2310)) ([d139ea1](https://github.com/mmogr/gglib/commit/d139ea1c3b3394584302980dadd6134cd29d732f))


### What it stopped getting wrong

* **proxy:** a failed draw's words stay on the machine that drew, where the endpoint sent them with a file's path ([#2308](https://github.com/mmogr/gglib/issues/2308)) ([4a3859e](https://github.com/mmogr/gglib/commit/4a3859eb0dc172d77d73ca9646bc3e9dc4c912ed)), closes [#2305](https://github.com/mmogr/gglib/issues/2305)
* **runtime:** a stopped picture holds the GPU until sd-server has stopped drawing, and its model stays loaded ([#2306](https://github.com/mmogr/gglib/issues/2306)) ([e2be867](https://github.com/mmogr/gglib/commit/e2be867e34ccaea85da2169a30acfe5602143ff1))

## [0.41.0-rc.6](https://github.com/mmogr/gglib/compare/v0.41.0-rc.5...v0.41.0-rc.6) (2026-12-02)


### What it stopped getting wrong

* **runtime:** a model sd-server cannot draw with fails its launch, where it passed and failed at the first draw ([#2302](https://github.com/mmogr/gglib/issues/2302)) ([594c886](https://github.com/mmogr/gglib/commit/594c8864a6a0d88a4fdd87f1e2028d7b161f0a10))
* **runtime:** a picture carries only the picture, where sd-server wrote the paths of the model files into it ([#2301](https://github.com/mmogr/gglib/issues/2301)) ([4967c37](https://github.com/mmogr/gglib/commit/4967c370d405242680a693a0b6d17d8c7f0b2df2))


### Internal

* **contracts:** the sd-recipes row watches the files the generation path moved to ([#2300](https://github.com/mmogr/gglib/issues/2300)) ([a09c548](https://github.com/mmogr/gglib/commit/a09c5484691db86cbae61b3152b58d310e8a32ea))
* **runtime:** sd-server starts with its file-view route off ([#2303](https://github.com/mmogr/gglib/issues/2303)) ([b02a8e6](https://github.com/mmogr/gglib/commit/b02a8e6b673046dc15bea8232a8a362cc9f6dac7))

## [0.41.0-rc.5](https://github.com/mmogr/gglib/compare/v0.41.0-rc.4...v0.41.0-rc.5) (2026-12-02)


### Internal

* **deps:** bump @types/react from 19.3.0 to 19.3.3 in the react group ([#2293](https://github.com/mmogr/gglib/issues/2293)) ([0028d6c](https://github.com/mmogr/gglib/commit/0028d6cc9779d80f5dd01e8af12dad45b42292a2))
* **deps:** bump the npm-compatible group with 4 updates ([#2295](https://github.com/mmogr/gglib/issues/2295)) ([e332597](https://github.com/mmogr/gglib/commit/e33259703d29a1a1d79ee1c2edb6957ba6147ec5))
* **deps:** bump typescript-eslint ([#2294](https://github.com/mmogr/gglib/issues/2294)) ([8294330](https://github.com/mmogr/gglib/commit/82943301144edd8f6d330a05d5d075c98fa3b248))
* **deps:** move stable-diffusion.cpp's pin from master-1106-532d2c1 to master-1141-e637c7b ([#2259](https://github.com/mmogr/gglib/issues/2259)) ([473989d](https://github.com/mmogr/gglib/commit/473989dfc315004d4b16eebf1fd82f8a697fb805))

## [0.41.0-rc.4](https://github.com/mmogr/gglib/compare/v0.41.0-rc.3...v0.41.0-rc.4) (2026-12-01)


### Internal

* **deps:** bump cross-spawn ([#2290](https://github.com/mmogr/gglib/issues/2290)) ([7b6a350](https://github.com/mmogr/gglib/commit/7b6a3501fdebf39577b9ff19b6264bdbfc0ffaec))

## [0.41.0-rc.3](https://github.com/mmogr/gglib/compare/v0.41.0-rc.2...v0.41.0-rc.3) (2026-12-01)


### ⚠ BREAKING CHANGES

* **runtime:** an engine gglib starts is no longer given exported `LLAMA_*`, `MTMD_*` or `AIP_*` variables, except `LLAMA_CACHE`, `LLAMA_GRAPH_REUSE_DISABLE` and `LLAMA_KV_ROWS_DISABLE`. Use gglib's own setting where there is one; drivers' variables (`CUDA_VISIBLE_DEVICES`, `GGML_VK_*`, `ONEAPI_*`) are still given.

### What gglib now does

* **core:** a client's reasoning_effort "none" turns thinking off, and a level a template rejects is called rejected ([d99664d](https://github.com/mmogr/gglib/commit/d99664d6864e34ca6d5498b9172718a7c37da394))


### What it stopped getting wrong

* **cli:** bold text and code in a reply can be read in a light terminal ([#2265](https://github.com/mmogr/gglib/issues/2265)) ([eec246d](https://github.com/mmogr/gglib/commit/eec246d0f65c0a5b643f62c1993d1520ebf45c8c)), closes [#2264](https://github.com/mmogr/gglib/issues/2264)
* **engine:** a prompt longer than a small context's batch does not end the app ([#2285](https://github.com/mmogr/gglib/issues/2285)) ([16e2988](https://github.com/mmogr/gglib/commit/16e29888f1355e2c56651a30efa3a992be3a6bea))
* **gui:** a reply's fold stays closed while the reply arrives, so its line says what the model is thinking ([#2258](https://github.com/mmogr/gglib/issues/2258)) ([0bad327](https://github.com/mmogr/gglib/commit/0bad327052d93dfd043044a82e51fb825fa02197))
* **runtime:** an engine starts without the shell's options ([#2284](https://github.com/mmogr/gglib/issues/2284)) ([c981237](https://github.com/mmogr/gglib/commit/c98123717c45d383d1d697eee2244f6a636d8f84))


### Documentation

* **adr:** ADR 0007's log records Qwen3-4B at b12774, where a budget of 0 alone still leaves the reasoning in the reply ([#2289](https://github.com/mmogr/gglib/issues/2289)) ([ef8b997](https://github.com/mmogr/gglib/commit/ef8b9971383481d688e098f3b634f6a328bf60ee)), closes [#2288](https://github.com/mmogr/gglib/issues/2288)


### Internal

* **contracts:** a tool question is asked without ignore_eos, and a refusal is recorded as one ([#2282](https://github.com/mmogr/gglib/issues/2282)) ([771b0ae](https://github.com/mmogr/gglib/commit/771b0ae15612cac66adbeda484d34dbf3448d97f))
* **deps:** bump the cargo-compatible group with 81 updates ([#2261](https://github.com/mmogr/gglib/issues/2261)) ([4424a7a](https://github.com/mmogr/gglib/commit/4424a7ae21e0f5f52586fff98ce463500ba9b8fe))
* **deps:** move llama.cpp's pin from b12359 to b12774 ([d99664d](https://github.com/mmogr/gglib/commit/d99664d6864e34ca6d5498b9172718a7c37da394))

## [0.41.0-rc.2](https://github.com/mmogr/gglib/compare/v0.41.0-rc.1...v0.41.0-rc.2) (2026-11-29)


### ⚠ BREAKING CHANGES

* **core:** a `gglib` command from 0.41.0-rc.1 or earlier stops reading a reply from a daemon of this release while the model thinks. `gglib chat`, `gglib q` and `gglib run show <id> --follow` say "an event without its number". The run goes on and its reply is saved, and a finished run reads as before; update the command with the daemon. The cause: a run's stream gains `event: thinking`, with no `id` and the data `{"line": "…"}`, and those readers refuse a named event they do not know. This release's reader, the window and ggchat pass over one.

### What gglib now does

* **core:** a person can wrap up a run's thinking, and the reply says so ([#2254](https://github.com/mmogr/gglib/issues/2254)) ([ce7c3da](https://github.com/mmogr/gglib/commit/ce7c3da77a18cdc2ac855d7bba542e5b4f06be20))
* **core:** while a model thinks, a run's stream says in one line what it is thinking, and the window shows it on the closed fold ([#2251](https://github.com/mmogr/gglib/issues/2251)) ([24baf05](https://github.com/mmogr/gglib/commit/24baf057c32c281a8967ea624324030b82428b54))


### Internal

* **contracts:** the saved rows of a reply whose thinking was wrapped up are recorded ([#2256](https://github.com/mmogr/gglib/issues/2256)) ([8ae9c4e](https://github.com/mmogr/gglib/commit/8ae9c4e3973082d7ae9b745c21fd92d0a0e0deb7))

## [0.41.0-rc.1](https://github.com/mmogr/gglib/compare/v0.40.0-rc.1...v0.41.0-rc.1) (2026-11-28)


### What gglib now does

* **gui:** the effort control offers the levels the model's template lists, and the CLI shows and notes them ([#2248](https://github.com/mmogr/gglib/issues/2248)) ([c09912e](https://github.com/mmogr/gglib/commit/c09912e6cf70a8655dd0ffcac848d7a399c6d065))
* **runtime:** a loop turn whose limit is gglib's own is given a thinking budget within it ([#2249](https://github.com/mmogr/gglib/issues/2249)) ([d260b34](https://github.com/mmogr/gglib/commit/d260b34a5c482a30459a791b21d8a74c3dc5d518))


### What it stopped getting wrong

* **agent:** gglib's own tool loop sends a step's reasoning back within the turn on a model whose template keeps it ([#2247](https://github.com/mmogr/gglib/issues/2247)) ([8efdd0d](https://github.com/mmogr/gglib/commit/8efdd0dbfdf5c00628ad8fa736da7a216471cc0e))


### Internal

* **deps:** bump taiki-e/install-action ([#2240](https://github.com/mmogr/gglib/issues/2240)) ([ca57a8f](https://github.com/mmogr/gglib/commit/ca57a8f1b40b3d0f1149063e35d902ad323822d0))

## [0.40.0-rc.1](https://github.com/mmogr/gglib/compare/v0.39.1-rc.1...v0.40.0-rc.1) (2026-11-24)


### ⚠ BREAKING CHANGES

* **download:** a rate-limited download waits, and the daemon answers a Hub limit with its reset ([#2237](https://github.com/mmogr/gglib/issues/2237))
* **hf:** HfPortError::RateLimited carries the bucket and the time to its reset, and reads "Hugging Face's rate limit lifts in 2:14".
* **gui:** GET /api/models/hf/tool-support/{model_id} is removed. A search hit and a model summary carry supports_tool_calls instead.
* **cli:** `gglib image` is now `gglib draw`, and in a chat `/draw <model>` is now `/draw with <model>`.

### What gglib now does

* **cli:** a --max-tool-iterations above the ceiling says so and runs at it ([#2225](https://github.com/mmogr/gglib/issues/2225)) ([f6d31ed](https://github.com/mmogr/gglib/commit/f6d31edf2a492647797b32a6e784530860118f70))
* **cli:** gglib chat export writes the file the chat page's Export saves ([#2228](https://github.com/mmogr/gglib/issues/2228)) ([edcb2bb](https://github.com/mmogr/gglib/commit/edcb2bb41b6c0db741fb589802e92f221150cc68))
* **cli:** gglib draw, and /draw with a description draws it ([#2209](https://github.com/mmogr/gglib/issues/2209)) ([97658ab](https://github.com/mmogr/gglib/commit/97658ab9e19e5ab75472628c03707c97df6caf43))
* **cli:** pictures in WezTerm and older iTerm2, links inside tmux 3.4, and an attached image drawn under its receipt ([#2234](https://github.com/mmogr/gglib/issues/2234)) ([e9929e0](https://github.com/mmogr/gglib/commit/e9929e00757b7a037410503ddcdd4db80ecc6ca5))
* **download:** a rate-limited download waits, and the daemon answers a Hub limit with its reset ([#2237](https://github.com/mmogr/gglib/issues/2237)) ([8e75189](https://github.com/mmogr/gglib/commit/8e75189213cab8db141b6081bb39bfa01a70da47))
* **gui:** the window counts down a Hub rate limit and asks again ([#2238](https://github.com/mmogr/gglib/issues/2238)) ([facd6ed](https://github.com/mmogr/gglib/commit/facd6ed94ee97780d95bde3115a0f45103f6212a))
* **hf:** a Hub rate limit carries its reset, and one-shot commands wait it out ([#2235](https://github.com/mmogr/gglib/issues/2235)) ([d2d84f2](https://github.com/mmogr/gglib/commit/d2d84f24a1777bb41130e8aaebe2dd1fa9092151))


### What it stopped getting wrong

* **ci:** every Label Check run finishes, so a cancelled one cannot block a merge ([#2213](https://github.com/mmogr/gglib/issues/2213)) ([d13fdc1](https://github.com/mmogr/gglib/commit/d13fdc1affbe2a478e3f6b0f76842e44f471e1cc))
* **gui:** a menu is as wide as its rows, and a long row wraps under itself ([#2205](https://github.com/mmogr/gglib/issues/2205)) ([2f7819f](https://github.com/mmogr/gglib/commit/2f7819f2e437c17cf84638a6facc71b84765b55f))
* **gui:** a search row reads whether its repo calls tools from the search ([#2230](https://github.com/mmogr/gglib/issues/2230)) ([5cf6fb2](https://github.com/mmogr/gglib/commit/5cf6fb2246ea80ce609d26ea0becca59fe1d2fb7)), closes [#2227](https://github.com/mmogr/gglib/issues/2227)
* **mcp:** a server's command may be the full path of a file with a space in it ([#2226](https://github.com/mmogr/gglib/issues/2226)) ([17d0c28](https://github.com/mmogr/gglib/commit/17d0c28702debc0320a0c1a9297dcdaf78b8ad5f))
* **proxy:** a start that cannot bind says the status's sentence, and a taken port is told from other reasons ([#2236](https://github.com/mmogr/gglib/issues/2236)) ([cb6653b](https://github.com/mmogr/gglib/commit/cb6653b4938627239bbcb9bd37ceea35361c6f2f))
* **proxy:** an audio part is measured at a stand-in, not its base64 length ([#2229](https://github.com/mmogr/gglib/issues/2229)) ([8347f9c](https://github.com/mmogr/gglib/commit/8347f9cce9253e7654efde0aba642299eca1efcf))
* **runtime:** a llama or image server that stops leaves its reason in gglib's log ([#2231](https://github.com/mmogr/gglib/issues/2231)) ([dd1519f](https://github.com/mmogr/gglib/commit/dd1519f54a488820c0b2610412439593b71588b7))
* **runtime:** an engine's files are installed as new files ([#2206](https://github.com/mmogr/gglib/issues/2206)) ([e9070a8](https://github.com/mmogr/gglib/commit/e9070a8750157d69828264eaa85d958d649c7ec4))


### Internal

* **cli:** an agreed source install's clone is tested on Windows too ([#2222](https://github.com/mmogr/gglib/issues/2222)) ([a71b103](https://github.com/mmogr/gglib/commit/a71b103e9ad4d963a60f3232723dbf0861026343))
* **core:** the tied_child test waits for every stand-in's pid ([#2211](https://github.com/mmogr/gglib/issues/2211)) ([ded7dd5](https://github.com/mmogr/gglib/commit/ded7dd58963750d0dd89423584926b355df78c5f))
* **daemon:** a daemon's orderly stop is tested on every OS, SIGTERM and Ctrl-Break ([#2223](https://github.com/mmogr/gglib/issues/2223)) ([344ca81](https://github.com/mmogr/gglib/commit/344ca81841b14e70c7d0cf1b27ef232b4c54ffd8))
* **deps:** move stable-diffusion.cpp's pin from master-1098-b521db4 to master-1106-532d2c1 ([#2202](https://github.com/mmogr/gglib/issues/2202)) ([188ec1b](https://github.com/mmogr/gglib/commit/188ec1b535877186beeead71b4be0e8b154d700a))
* **download:** a broken connection's reconnect is checked without a one-second wall-clock bound ([#2220](https://github.com/mmogr/gglib/issues/2220)) ([fb91209](https://github.com/mmogr/gglib/commit/fb912094bc880a80e6a8229e3e9912073423b610))
* **mcp:** a path through the root's canonical name keeps its own names ([#2224](https://github.com/mmogr/gglib/issues/2224)) ([4917e78](https://github.com/mmogr/gglib/commit/4917e78a8ad51d73df66d2fedd58da5a28a15e80))
* **proxy:** a planted slot file is dated by the clock the proxy reads ([#2218](https://github.com/mmogr/gglib/issues/2218)) ([14a2364](https://github.com/mmogr/gglib/commit/14a2364177750bad9728e975b22a3e373e98422b))
* **tray:** the panel's place on macOS and Windows is a pure function, tested on every system ([#2221](https://github.com/mmogr/gglib/issues/2221)) ([6c25a6d](https://github.com/mmogr/gglib/commit/6c25a6d8e31d0ab1b847b3f186b8a4472f3901a8))

## [0.39.1-rc.1](https://github.com/mmogr/gglib/compare/v0.39.0-rc.3...v0.39.1-rc.1) (2026-11-22)


### Internal

* **deps:** bump the cargo and npm dependencies to the newest versions their ranges allow ([#2200](https://github.com/mmogr/gglib/issues/2200)) ([344fc6a](https://github.com/mmogr/gglib/commit/344fc6a69394b585830bbcba7042747bb27b92d5))

## [0.39.0-rc.3](https://github.com/mmogr/gglib/compare/v0.39.0-rc.2...v0.39.0-rc.3) (2026-11-21)


### What gglib now does

* **chat:** an exported chat carries its images ([#2131](https://github.com/mmogr/gglib/issues/2131)) ([52a79b7](https://github.com/mmogr/gglib/commit/52a79b797b913ce17468a779180ee36c4c3a26e2))
* **cli:** run start sends images with the prompt ([#2145](https://github.com/mmogr/gglib/issues/2145)) ([5efb0f8](https://github.com/mmogr/gglib/commit/5efb0f8e8e6e2cd1ff1e7c9c42a072cb8c75758e))
* **cli:** the proxy dashboard says what a request's images cost ([#2133](https://github.com/mmogr/gglib/issues/2133)) ([9f53e87](https://github.com/mmogr/gglib/commit/9f53e878064c03a74cdb91c025c26b4d8e70aedd))
* **gui:** the endpoint's recent requests say what a request's images cost ([#2134](https://github.com/mmogr/gglib/issues/2134)) ([43612f5](https://github.com/mmogr/gglib/commit/43612f580f9806dcbf56a4a21fb4c57ae647deef))
* **proxy:** a request's record says its images, their estimate and its measured prompt tokens ([#2132](https://github.com/mmogr/gglib/issues/2132)) ([edc499a](https://github.com/mmogr/gglib/commit/edc499a5a41c06ab420a0f6dbdeeaa9cb9b01466))


### What it stopped getting wrong

* **agent:** a run whose final reply is no answer ends as "the model gave no answer" ([#2136](https://github.com/mmogr/gglib/issues/2136)) ([89291be](https://github.com/mmogr/gglib/commit/89291be0b1cc513f9a6ad9c35dcb6d099bccdadc))
* **agent:** the proxy's own notice is never read as the model's reply ([#2140](https://github.com/mmogr/gglib/issues/2140)) ([c1f802c](https://github.com/mmogr/gglib/commit/c1f802c3c01c1b3effb0d18bab07b1b805c31198)), closes [#1946](https://github.com/mmogr/gglib/issues/1946)
* **cli:** a question with no model named asks the library's only chat model, and says which ([#2142](https://github.com/mmogr/gglib/issues/2142)) ([2617ffe](https://github.com/mmogr/gglib/commit/2617ffe3c44c1ed018550dbc4b2ba792114ef8a6))
* **core:** a test build refuses the per-user data folder ([#2138](https://github.com/mmogr/gglib/issues/2138)) ([11fb969](https://github.com/mmogr/gglib/commit/11fb96927699c022b6749655652f55a9cc322c98)), closes [#2088](https://github.com/mmogr/gglib/issues/2088)
* **gui:** New chat with nothing loaded opens on the library's only chat model, or says what to do ([#2143](https://github.com/mmogr/gglib/issues/2143)) ([736cbe7](https://github.com/mmogr/gglib/commit/736cbe75e20ca147f2e693c09849b9bc6b3aaac7)), closes [#2063](https://github.com/mmogr/gglib/issues/2063)
* **gui:** the chat page's waiting and empty states are not pinned to the corner ([#2192](https://github.com/mmogr/gglib/issues/2192)) ([8ba00bf](https://github.com/mmogr/gglib/commit/8ba00bfd0faae91bba00996a5db9588c858506e8))
* **runtime:** an uninstall on Windows removes a folder link and not what it points at ([#2170](https://github.com/mmogr/gglib/issues/2170)) ([769ecc5](https://github.com/mmogr/gglib/commit/769ecc50601ddb985e2eb19a3d26d3df2c6f66ec)), closes [#2180](https://github.com/mmogr/gglib/issues/2180)


### Internal

* **app-services:** the Unix-only tests say why ([#2178](https://github.com/mmogr/gglib/issues/2178)) ([cd819d5](https://github.com/mmogr/gglib/commit/cd819d5954a7b5fdd5a9036a20d35c16f740c15b))
* **axum:** a folder said through a link is tested on Windows, with a junction ([#2166](https://github.com/mmogr/gglib/issues/2166)) ([69829a8](https://github.com/mmogr/gglib/commit/69829a82a0611dcb24eb3f472b974d7b5695d6da))
* **axum:** the tests that start an MCP server start one that runs on Windows too ([#2165](https://github.com/mmogr/gglib/issues/2165)) ([578ee31](https://github.com/mmogr/gglib/commit/578ee312643c3a9b95a56914886f39197edf6250))
* **cache:** the Rust caches keep one key across runner images, and main saves them every night ([#2147](https://github.com/mmogr/gglib/issues/2147)) ([650cca5](https://github.com/mmogr/gglib/commit/650cca5d5067b0e58a0965a9b1dfe994f4201512))
* **cli:** a model being served is refused on Windows as on Unix ([#2157](https://github.com/mmogr/gglib/issues/2157)) ([c0f3645](https://github.com/mmogr/gglib/commit/c0f3645f41fb3521ac12d1bd2a653357ff35a712))
* **cli:** check-deps and the source installs are tested with stand-in tools on Windows ([#2171](https://github.com/mmogr/gglib/issues/2171)) ([7d35e4d](https://github.com/mmogr/gglib/commit/7d35e4d3de08c06758d05a351a145edcabbfaeba))
* **cli:** mcp test starts its stand-in server on Windows ([#2173](https://github.com/mmogr/gglib/issues/2173)) ([422e2f9](https://github.com/mmogr/gglib/commit/422e2f9e753877fe64c565873895d136a9d7c6a1))
* **cli:** on Windows an installed copy names the copy to run and hands nothing over ([#2172](https://github.com/mmogr/gglib/issues/2172)) ([b3d8af8](https://github.com/mmogr/gglib/commit/b3d8af818d1173064811cf0d42a387d66b1cfbfa))
* **cli:** the copies listed by config paths are tested on Windows too ([#2150](https://github.com/mmogr/gglib/issues/2150)) ([0fb7edd](https://github.com/mmogr/gglib/commit/0fb7edd0ff86d2c9d875bb9f459cfda5a5a236c5))
* **core:** a test makes a folder link the same way on every OS ([#2151](https://github.com/mmogr/gglib/issues/2151)) ([43f23fc](https://github.com/mmogr/gglib/commit/43f23fc294935af2ca3d4d09ccc12e188639329a))
* **core:** a test makes a folder unwritable the same way on every OS ([#2179](https://github.com/mmogr/gglib/issues/2179)) ([9ec3d37](https://github.com/mmogr/gglib/commit/9ec3d37660e7c9ca19c05704a3fc89feb5eb50b0))
* **core:** every test names its own data root ([#2137](https://github.com/mmogr/gglib/issues/2137)) ([3e23f81](https://github.com/mmogr/gglib/commit/3e23f810aeb5938041074218a52cf4dea3f08e7d))
* **core:** the private-file tests say what is Unix's and run the rest on Windows ([#2177](https://github.com/mmogr/gglib/issues/2177)) ([de546c6](https://github.com/mmogr/gglib/commit/de546c6f4e181541737ea4f6abacb69578db5fb5))
* **db:** the link and database-file tests run on Windows ([#2176](https://github.com/mmogr/gglib/issues/2176)) ([22322c1](https://github.com/mmogr/gglib/commit/22322c199a620fa37aaddb2ca220d631e76916e7))
* **deps:** bump taiki-e/install-action ([#2196](https://github.com/mmogr/gglib/issues/2196)) ([1281d5f](https://github.com/mmogr/gglib/commit/1281d5f1748172bcbc7aa24b632c41902edb171f))
* **deps:** bump the cargo and npm dependencies to the newest versions their ranges allow ([#2198](https://github.com/mmogr/gglib/issues/2198)) ([f8b2f55](https://github.com/mmogr/gglib/commit/f8b2f55d5e699dbf937b5a858e7b5ee16442cab9))
* **deps:** bump the tauri-crates group with 8 updates ([#2195](https://github.com/mmogr/gglib/issues/2195)) ([41d5583](https://github.com/mmogr/gglib/commit/41d558302a78ccb1102a18cfcbf7ac71e3a464c1))
* **download:** the Python environment tests run on Windows ([#2175](https://github.com/mmogr/gglib/issues/2175)) ([d30c226](https://github.com/mmogr/gglib/commit/d30c226c5356c5d4025012e254d868301e1bc9ee))
* **gui:** the menu's and the layer shell's tests say which system they are for ([#2169](https://github.com/mmogr/gglib/issues/2169)) ([aeff32a](https://github.com/mmogr/gglib/commit/aeff32ae82d91aa124e5e4a32aa6c35dfe19198a))
* **issues:** a new issue is a sentence and not a form ([#2156](https://github.com/mmogr/gglib/issues/2156)) ([1996892](https://github.com/mmogr/gglib/commit/19968926fbdf17bfe2622b624193065ff06e8b84))
* **issues:** a reply on an issue can add a missing label ([#2155](https://github.com/mmogr/gglib/issues/2155)) ([9d94740](https://github.com/mmogr/gglib/commit/9d947408542bcbe41aaa923404908b0f318484bc))
* **issues:** an issue's labels are read from its own words ([#2154](https://github.com/mmogr/gglib/issues/2154)) ([abfe9e1](https://github.com/mmogr/gglib/commit/abfe9e1a59c8454fc1d7ce6b0547e017ef35424a))
* **mcp:** a link out of the working folder is tested on Windows, with a junction ([#2164](https://github.com/mmogr/gglib/issues/2164)) ([dc40da4](https://github.com/mmogr/gglib/commit/dc40da4b725d0dd16b32c1aff324458b0226d904))
* **mcp:** the search order is tested under Unix's and Windows' rules on every OS ([#2152](https://github.com/mmogr/gglib/issues/2152)) ([d77c51f](https://github.com/mmogr/gglib/commit/d77c51f8ca94e256d2cc3497a4bbb40b9bd8fd7b))
* **mcp:** the tests that start an MCP server start one that runs on Windows too ([#2148](https://github.com/mmogr/gglib/issues/2148)) ([eb8631d](https://github.com/mmogr/gglib/commit/eb8631dee7bb21c300b5f1bd85a0592085eb5f9a))
* **release:** a release PR behind its branch fails a check of its own ([#2194](https://github.com/mmogr/gglib/issues/2194)) ([811f3d8](https://github.com/mmogr/gglib/commit/811f3d840ba0a7596a74f1e6eafeff3c62f1b3fa)), closes [#2193](https://github.com/mmogr/gglib/issues/2193)
* **runtime:** a zip release is unpacked under test on Windows too ([#2167](https://github.com/mmogr/gglib/issues/2167)) ([8683cc3](https://github.com/mmogr/gglib/commit/8683cc3912c41291d042389af63123c147a803be))
* **runtime:** starting and asking an engine is tested on Windows too ([#2160](https://github.com/mmogr/gglib/issues/2160)) ([fbd4d55](https://github.com/mmogr/gglib/commit/fbd4d55862c596de6182d170f980a6eb9b383283))
* **runtime:** stopping a process is tested on Windows too ([#2149](https://github.com/mmogr/gglib/issues/2149)) ([a37633e](https://github.com/mmogr/gglib/commit/a37633ef5abda5043817e7b0ec7c6c6b32f616b5))
* **runtime:** the build steps are tested on Windows too ([#2161](https://github.com/mmogr/gglib/issues/2161)) ([3193b60](https://github.com/mmogr/gglib/commit/3193b60049e97801b02fb7243a1efe658d0ad629))
* **runtime:** the source checkout is tested on Windows too ([#2168](https://github.com/mmogr/gglib/issues/2168)) ([e5bd106](https://github.com/mmogr/gglib/commit/e5bd106e80fddde6568daf7c780a1a2f20e56cd7))

## [0.39.0-rc.2](https://github.com/mmogr/gglib/compare/v0.39.0-rc.1...v0.39.0-rc.2) (2026-11-20)


### What gglib now does

* **cli:** a gglib too old for the library hands the command to one that opens it ([#2130](https://github.com/mmogr/gglib/issues/2130)) ([100e83f](https://github.com/mmogr/gglib/commit/100e83fe1ad1758159af3d46f0a6fd97f69bf610))


### What it stopped getting wrong

* **cli:** a question whose model could not load ends with why, and nothing after it ([#2122](https://github.com/mmogr/gglib/issues/2122)) ([e375082](https://github.com/mmogr/gglib/commit/e3750823367495a453185ddb7c936acf9c6bf378))


### Documentation

* **contributing:** a dev build beside an installed gglib needs its own endpoint port too ([#2120](https://github.com/mmogr/gglib/issues/2120)) ([1bdf05c](https://github.com/mmogr/gglib/commit/1bdf05c6aef54ce164c78e9801798545d37615d2))


### Internal

* **deps:** bump taiki-e/install-action ([#2129](https://github.com/mmogr/gglib/issues/2129)) ([be60327](https://github.com/mmogr/gglib/commit/be60327467aaa4ccd2dccff2b2b02c3e83c52929))
* **promote:** a blank Promote takes the newest candidate, past candidates that can never ship ([#2126](https://github.com/mmogr/gglib/issues/2126)) ([3ee3c47](https://github.com/mmogr/gglib/commit/3ee3c47229c9c02f456433b668ffd9c0914958e1))
* **promote:** the stable release is tagged from its candidate again, and main stays a candidate ([#2125](https://github.com/mmogr/gglib/issues/2125)) ([02efb76](https://github.com/mmogr/gglib/commit/02efb76be86d07ab223b56824281ae84ea4749d5))
* **release:** a newly opened release PR is found, so its lockfiles and links are put right ([#2124](https://github.com/mmogr/gglib/issues/2124)) ([aedfb55](https://github.com/mmogr/gglib/commit/aedfb55d769f6ba8cd861d969de86f99cea001c2))
* **release:** a stable version set by hand is held to the newest, released as the latest, and stable follows it ([#2127](https://github.com/mmogr/gglib/issues/2127)) ([9b5efe2](https://github.com/mmogr/gglib/commit/9b5efe2cc88bf5b99ddaa2f2f76158d831a7c594))
* **runtime:** a render waiting behind a waiting render is told so ([#2121](https://github.com/mmogr/gglib/issues/2121)) ([33b74cf](https://github.com/mmogr/gglib/commit/33b74cfd7c5a760ba828f98ab583c324e07fd18e))

## [0.39.0-rc.1](https://github.com/mmogr/gglib/compare/v0.38.0-rc.2...v0.39.0-rc.1) (2026-11-19)


### What gglib now does

* **cli:** an image a tool makes is shown in the terminal, in iTerm2, kitty and Ghostty ([#2115](https://github.com/mmogr/gglib/issues/2115)) ([7bd1cf8](https://github.com/mmogr/gglib/commit/7bd1cf8379af88b89478cf799da19e728f5f886e))
* **cli:** an image's marker in a chat is a link that opens the image ([#2114](https://github.com/mmogr/gglib/issues/2114)) ([f479c81](https://github.com/mmogr/gglib/commit/f479c81cf5ac2ac9fd940b206712c3b0b05c02f2))


### What it stopped getting wrong

* **cli:** a question continued into chat can draw ([#2110](https://github.com/mmogr/gglib/issues/2110)) ([f9a298e](https://github.com/mmogr/gglib/commit/f9a298e898d08c9aed56f985a9d7b6b6a63c2886))
* **cli:** text written beside a tool call is shown before the tool, apart from the reply ([#2113](https://github.com/mmogr/gglib/issues/2113)) ([45d68d2](https://github.com/mmogr/gglib/commit/45d68d2a6c629531be57c3caad3998fc8f742d20))


### Internal

* **promote:** the stable release lands on its branch, through a pull request that merges itself ([#2119](https://github.com/mmogr/gglib/issues/2119)) ([da852bb](https://github.com/mmogr/gglib/commit/da852bbb53edc31ca16f0d689b1868fc06cd5db4))

## [0.38.0-rc.2](https://github.com/mmogr/gglib/compare/v0.38.0-rc.1...v0.38.0-rc.2) (2026-11-18)


### ⚠ BREAKING CHANGES

* **release:** a Homebrew install from before reinstalls once: brew uninstall gglib (or brew uninstall --cask gglib-gui), then brew install mmogr/tap/gglib. On Linux, or for the command alone, the package is now mmogr/tap/gglib-cli.

### What gglib now does

* **cli:** gglib gui opens the macOS app wherever it is installed ([#2104](https://github.com/mmogr/gglib/issues/2104)) ([802764d](https://github.com/mmogr/gglib/commit/802764d95aa58680b99f8cf960bd5528942d077a))
* **release:** brew install mmogr/tap/gglib installs the desktop app with the command-line tool ([#2105](https://github.com/mmogr/gglib/issues/2105)) ([b535e30](https://github.com/mmogr/gglib/commit/b535e3066fc9bc20a930d4a2484561c96400072f))


### What it stopped getting wrong

* **ci:** an approval commit names a list by its length ([#2076](https://github.com/mmogr/gglib/issues/2076)) ([82dc556](https://github.com/mmogr/gglib/commit/82dc5568d1c4368c968558a0946c65453746f7db))
* **ci:** approving an engine trial no longer refuses on a real terminal ([#2098](https://github.com/mmogr/gglib/issues/2098)) ([1a0d6a4](https://github.com/mmogr/gglib/commit/1a0d6a49d2544f4a4fb4e4a3a28fad1e54c03b87)), closes [#2097](https://github.com/mmogr/gglib/issues/2097)
* **ci:** system packages come through one action, cached, with a mirror guard that names no mirror ([#2103](https://github.com/mmogr/gglib/issues/2103)) ([ff14f61](https://github.com/mmogr/gglib/commit/ff14f61419c06a4753efbcaa1bffd4064e591453)), closes [#2102](https://github.com/mmogr/gglib/issues/2102)
* **ci:** the browser-engine tests run in Playwright's image, with nothing installed by apt ([#2101](https://github.com/mmogr/gglib/issues/2101)) ([e2c1761](https://github.com/mmogr/gglib/commit/e2c1761e3b2e648251cb15c52878fb88443146ca)), closes [#2100](https://github.com/mmogr/gglib/issues/2100)
* **core:** the log file keeps what gglib did, not only its warnings ([#2092](https://github.com/mmogr/gglib/issues/2092)) ([157d741](https://github.com/mmogr/gglib/commit/157d741586e8750afdb8316c7344718fb2384be3)), closes [#2084](https://github.com/mmogr/gglib/issues/2084)
* **frontend:** a path wraps after a separator, not inside a folder's name ([#2093](https://github.com/mmogr/gglib/issues/2093)) ([5a0561d](https://github.com/mmogr/gglib/commit/5a0561dff8f157c7ddc5237ad4607f9c92ef2f8e)), closes [#2085](https://github.com/mmogr/gglib/issues/2085)
* **runtime:** on Windows an NVIDIA GPU gets the CUDA build without the CUDA toolkit ([#2090](https://github.com/mmogr/gglib/issues/2090)) ([c1f0120](https://github.com/mmogr/gglib/commit/c1f012019a0474251c78b97ecfbf04a66a4947eb)), closes [#2082](https://github.com/mmogr/gglib/issues/2082)
* **runtime:** the image engine's Linux download is refused where the system's glibc is too old ([#2078](https://github.com/mmogr/gglib/issues/2078)) ([8e4ab2d](https://github.com/mmogr/gglib/commit/8e4ab2df3d88cbce6a7b33d361c0f2db8f0ade44))
* **tauri:** the window no longer says gglib isn't running while the daemon is healthy ([#2091](https://github.com/mmogr/gglib/issues/2091)) ([deefc7c](https://github.com/mmogr/gglib/commit/deefc7c4311eb8e1395556078e80731b584f0f0a)), closes [#2083](https://github.com/mmogr/gglib/issues/2083)


### Documentation

* **readme:** Quick Start shows one install per system ([#2106](https://github.com/mmogr/gglib/issues/2106)) ([4f3de44](https://github.com/mmogr/gglib/commit/4f3de442c65def335687060889f8245c1285c937))


### Internal

* a pin moves only once its engine has been tried on the owner's machine ([#2087](https://github.com/mmogr/gglib/issues/2087)) ([d39487c](https://github.com/mmogr/gglib/commit/d39487c2b8cff79e420732d40de3f4cc90c3a2e1))
* a pin pull request's engine is tried on the owner's machine with one command ([#2086](https://github.com/mmogr/gglib/issues/2086)) ([af6b897](https://github.com/mmogr/gglib/commit/af6b89732f80f4dbbb5444b37d29615c6c2a8b4e))
* a test of a server that is not there holds its port ([#2096](https://github.com/mmogr/gglib/issues/2096)) ([740ddd1](https://github.com/mmogr/gglib/commit/740ddd1dff58f1293ec3e5068330b4dc922e809a))
* **deps:** bump playwright ([#2099](https://github.com/mmogr/gglib/issues/2099)) ([2cd46ff](https://github.com/mmogr/gglib/commit/2cd46ff332f66ba423135887914bb4f013c0fe4b))
* **deps:** bump the cargo and npm dependencies to the newest versions their ranges allow ([#2072](https://github.com/mmogr/gglib/issues/2072)) ([fe4646f](https://github.com/mmogr/gglib/commit/fe4646fbee11fb3d13366e45af8cefcbfe971418))
* **deps:** move llama.cpp's pin from b12110 to b12359 ([#2074](https://github.com/mmogr/gglib/issues/2074)) ([a804a38](https://github.com/mmogr/gglib/commit/a804a3805aa3764df795bf8685815b22d955cb23))
* **deps:** move stable-diffusion.cpp's pin from master-1025-8ee08e3 to master-1098-b521db4 ([#2094](https://github.com/mmogr/gglib/issues/2094)) ([8548696](https://github.com/mmogr/gglib/commit/85486961717c226e1ac242ab56ce2e1f883d0184))
* **deps:** the release-please CLI resolves minimatch 11, past GHSA-g3hv-75wg-m249 ([#2108](https://github.com/mmogr/gglib/issues/2108)) ([6c4f891](https://github.com/mmogr/gglib/commit/6c4f891f59f47adf9ef7830f61761616cd523328))

## [0.38.0-rc.1](https://github.com/mmogr/gglib/compare/v0.37.0-rc.1...v0.38.0-rc.1) (2026-11-17)


### ⚠ BREAKING CHANGES

* **runtime:** the model gglib suggests, and what its suggestion downloads, changed on every OS. `gglib up`, setup's "Get it" and the Library's suggested download now take the suggested model's Q4_K_M size, where they took the largest size that fit. A model is suggested only if a load serves it its full 32K of context on this machine; failing that, the one served the most context, if 8K or more. So some machines are suggested a smaller model than before: with no GPU, 6 and 9 GiB of RAM get the 3B (was the 7B), 16 GiB the 7B (was the 14B) and 24 GiB the 14B (was the 30B); a 7 GiB card gets the 3B (was the 7B); an 18 GB Mac gets the 7B (was the 14B). A GPU whose memory cannot be read gets no suggestion. A download that names no size is judged by the load's own budget: with no GPU that is three quarters of RAM, not all of it, and with an unreadable GPU it takes the smallest size. Models already downloaded are not touched, and any size can still be chosen by hand.
* **cli:** an answer piped to a question is no longer read: `echo y | gglib model remove 3` refuses, so pass `--yes` (or `--param-count` to `gglib model add`). A confirmation nobody could answer exits 1, where it printed "cancelled" and exited 0. `gglib daemon stop --remote` from a script, or with its error output sent to a file, needs `--yes`.
* **proxy:** an install that never set `proxy-autostart` now has the endpoint on when gglib starts, on the stored port and address, and `gglib config reset` turns it on too; `gglib config set proxy-autostart false` keeps it off. With `proxy-host` stored as `0.0.0.0`, the endpoint that start brings up, and the one `gglib up` starts, listen on every address and demand a key, generated when none is stored; `up` no longer forces `127.0.0.1`. A `gglib serve`, `gglib proxy` or `gglib model load --pin` that finds a running endpoint of another shape no longer attaches to it or is refused for it: in a terminal it asks, and in a script it changes nothing and exits non-zero, so pass `-y` to switch. From a cold start nothing is asked: the command launches gglib with the endpoint off and starts its own. `POST /api/proxy/start` and `/api/proxy/start-pinned` answer an endpoint of another shape with 409 `endpoint_differs` where they answered 200; send `replace: true` to switch it.
* **host:** `LaunchPlan::command_line` takes the shell to write for and returns a `CommandLine` (the shell, the program, each argument and the whole line), not a `String`. A CLI or desktop app from this release that meets a running service from before it shows no launch line and says the service is an older build; stop the service and start it again.
* **paths:** a library gglib 0.37 or earlier wrote on Windows that holds a model or a chat folder is refused, since those builds stored each such path with the `\\?\` prefix. Move its gglib.db aside, and gglib.db-wal and gglib.db-shm with it if they are beside it (`gglib config paths` shows where), then start gglib again for a new library. The old one's chats, settings, tool servers, and benchmark, compare and tune history stay in the moved file. Add your models with `gglib model add <file>`; the model files are not touched. Any other library, every one made on macOS or Linux among them, is upgraded as usual.

### What gglib now does

* **installer:** after the Windows install, gglib runs in a new terminal ([#2024](https://github.com/mmogr/gglib/issues/2024)) ([aee563c](https://github.com/mmogr/gglib/commit/aee563cf85a0b7e62a6348c2d8445d32cec950ac))
* **proxy:** the endpoint is on when gglib starts, and switching it asks first ([#2037](https://github.com/mmogr/gglib/issues/2037)) ([4eb2a6f](https://github.com/mmogr/gglib/commit/4eb2a6fc0ffb49521417ae7cb1e2c17eb3c18cb0))
* **runtime:** an engine missing Microsoft's runtime can be repaired from gglib ([#2033](https://github.com/mmogr/gglib/issues/2033)) ([10abc3f](https://github.com/mmogr/gglib/commit/10abc3f02e8226395dac6deb1c80c07d8047ab31))
* **tauri:** a second launch shows the first window and passes on its arguments ([#2007](https://github.com/mmogr/gglib/issues/2007)) ([201ae5e](https://github.com/mmogr/gglib/commit/201ae5e6345900a30e484a9e7fccbc85b14932da))


### What it stopped getting wrong

* **agent:** Thinking off tells the model's template too, so the reply is the answer and the title is a title ([#2049](https://github.com/mmogr/gglib/issues/2049)) ([9fd5b2c](https://github.com/mmogr/gglib/commit/9fd5b2ca8a4a208a8ee25bfdef0a1559d5897a18))
* **app-services:** a load goes on when the endpoint cannot start, and says why it is off ([#2059](https://github.com/mmogr/gglib/issues/2059)) ([1a9e06c](https://github.com/mmogr/gglib/commit/1a9e06c7753a95e7e3ec86457f76139b6366c998))
* **chat:** the thread follows a reply to its end in the desktop app ([#1967](https://github.com/mmogr/gglib/issues/1967)) ([84226cf](https://github.com/mmogr/gglib/commit/84226cf802c2d0903f8b3f931f488469f956424b)), closes [#1966](https://github.com/mmogr/gglib/issues/1966)
* **cli:** a chat or question started in a system folder reads no files, and says so ([#2042](https://github.com/mmogr/gglib/issues/2042)) ([fa8bd6a](https://github.com/mmogr/gglib/commit/fa8bd6aed667be4a333e7a2c07bae585a842d13c))
* **cli:** a question is asked only of a terminal, and a script answers it with a flag ([#2043](https://github.com/mmogr/gglib/issues/2043)) ([467d40e](https://github.com/mmogr/gglib/commit/467d40ecdc8e15c53282d291cee2abad3f883f50))
* **cli:** check-deps tells an installed gglib what it needs, not what a source build needs ([#2019](https://github.com/mmogr/gglib/issues/2019)) ([667b86f](https://github.com/mmogr/gglib/commit/667b86ff1370953e002c6c484a2ee17aa3cac7c7))
* **cli:** gglib.exe has an 8 MB stack on Windows, so a debug build starts ([#1973](https://github.com/mmogr/gglib/issues/1973)) ([5156af2](https://github.com/mmogr/gglib/commit/5156af2b6f3d5e24220cc8952a3f8ea6fe29caca)), closes [#1969](https://github.com/mmogr/gglib/issues/1969)
* **cli:** the CLI's tables fit the terminal they are printed in ([#2040](https://github.com/mmogr/gglib/issues/2040)) ([6d13f7a](https://github.com/mmogr/gglib/commit/6d13f7abc7880dfdc6e4390ffe147a5cd7f60c87))
* **core:** waiting for the endpoint ends at its limit ([#1976](https://github.com/mmogr/gglib/issues/1976)) ([b46effd](https://github.com/mmogr/gglib/commit/b46effd1368b0d9d6d5af4ed81c6c97c98984c9d)), closes [#1972](https://github.com/mmogr/gglib/issues/1972)
* **daemon:** a service whose console window closes kills its engines at once ([#2001](https://github.com/mmogr/gglib/issues/2001)) ([4196bc3](https://github.com/mmogr/gglib/commit/4196bc395976902dfd1fcf9e1740f0c2c6066cf9))
* **daemon:** the service's pid is read on Windows, and a gone process is seen as gone ([#1990](https://github.com/mmogr/gglib/issues/1990)) ([a6e3676](https://github.com/mmogr/gglib/commit/a6e36766402ee4668195c0c751f0dd206fe14756))
* **download:** a quiet or dropped connection is reconnected and the download goes on, and a resume no longer stops the service answering ([#2066](https://github.com/mmogr/gglib/issues/2066)) ([0ae484b](https://github.com/mmogr/gglib/commit/0ae484bbb88ebfeae571911ff693e0c3268fd86f))
* **host:** the app says what machine the service is on, and the launch line is written for that machine's shell ([#2022](https://github.com/mmogr/gglib/issues/2022)) ([a848f51](https://github.com/mmogr/gglib/commit/a848f512b801787475c2cffd91cc465d1e1ce5b5))
* **installer:** an install or uninstall on Windows stops gglib's service before it changes a file ([#2052](https://github.com/mmogr/gglib/issues/2052)) ([f45dbf5](https://github.com/mmogr/gglib/commit/f45dbf565d50355bb04e040c00fd774630236da2))
* **mcp:** stopping a server stops everything it started ([#2044](https://github.com/mmogr/gglib/issues/2044)) ([8a6ae20](https://github.com/mmogr/gglib/commit/8a6ae201661b117774d1991a1eaf9a64ed34dcf4))
* **mcp:** the file tools read a /-rooted path and print paths with / on Windows ([#1975](https://github.com/mmogr/gglib/issues/1975)) ([c5782c7](https://github.com/mmogr/gglib/commit/c5782c7acd759b4976fd3a65132ed3202763d2f9)), closes [#1971](https://github.com/mmogr/gglib/issues/1971)
* **mcp:** the tool finder finds Windows programs, and --args takes flags ([#1998](https://github.com/mmogr/gglib/issues/1998)) ([8afa329](https://github.com/mmogr/gglib/commit/8afa329f9fedcb04899ef5b46808240c68c11b7b))
* **paths:** a path is stored, shown and handed to an engine without Windows' verbatim prefix ([#2014](https://github.com/mmogr/gglib/issues/2014)) ([2e1dc49](https://github.com/mmogr/gglib/commit/2e1dc49a58525d0b7f3df1d2fcd379334c0d18d6))
* **process:** a program gglib asks what it is has ten seconds to answer ([#1994](https://github.com/mmogr/gglib/issues/1994)) ([70aa508](https://github.com/mmogr/gglib/commit/70aa50815666d70c5b7d08e8e2ac38aa4bb45986))
* **process:** on Windows the engines end with the service, however it ends ([#2017](https://github.com/mmogr/gglib/issues/2017)) ([0411f5a](https://github.com/mmogr/gglib/commit/0411f5ac31745dc8d3a1ad74536029656f29da0c))
* **process:** the service starts hidden, on a console of its own, and a captured command ends ([#1987](https://github.com/mmogr/gglib/issues/1987)) ([9a5229b](https://github.com/mmogr/gglib/commit/9a5229b2871df4e19f93df66fd24b001494bf9d5))
* **proxy:** starting a model says the endpoint is on, as every start does ([#2009](https://github.com/mmogr/gglib/issues/2009)) ([3fba298](https://github.com/mmogr/gglib/commit/3fba298ff526c5bd4f472613df939e1ad8ef3888))
* **runtime:** a machine with no GPU is fitted to its RAM, and says so ([#2029](https://github.com/mmogr/gglib/issues/2029)) ([a33e827](https://github.com/mmogr/gglib/commit/a33e82799339ed1c543cb6c9b02b2df555f9e169))
* **runtime:** a model that cannot load says why ([#2031](https://github.com/mmogr/gglib/issues/2031)) ([d2c9681](https://github.com/mmogr/gglib/commit/d2c96810e7598d701bbb6d1d4232708e03aa4d35))
* **runtime:** a suggested size, and every size the picker calls fitting, fits by the load's own rule ([9389a91](https://github.com/mmogr/gglib/commit/9389a913bc6f77441178928a42375fb391797af5))
* **runtime:** an engine just written is asked again while Linux calls it busy ([#2056](https://github.com/mmogr/gglib/issues/2056)) ([d7a16a5](https://github.com/mmogr/gglib/commit/d7a16a5f1a5d42c79364f573f68afbe8f592aec9))
* **runtime:** an engine missing a library is said to be not working, with the reason ([#2016](https://github.com/mmogr/gglib/issues/2016)) ([014746d](https://github.com/mmogr/gglib/commit/014746dcc066ac37a85e73ab02c3cadf9a60d389))
* **runtime:** the CPU build is chosen when no Vulkan device is a GPU ([#2000](https://github.com/mmogr/gglib/issues/2000)) ([0ffc967](https://github.com/mmogr/gglib/commit/0ffc9675b2ad7b39db51619fbc89287ece678402))
* **runtime:** the launch line starts the engine gglib runs, on any free port, and says when the engine is not installed ([#2057](https://github.com/mmogr/gglib/issues/2057)) ([1a14ccb](https://github.com/mmogr/gglib/commit/1a14ccbe0b93b25ac44cd808a8c9f66bf1004271))
* **setup:** an engine that needs Microsoft's runtime is installed and not working, not a failed install ([#2064](https://github.com/mmogr/gglib/issues/2064)) ([55dcd67](https://github.com/mmogr/gglib/commit/55dcd67342104b4fbcc7fa118696edae6781d513))
* **tauri:** the app answers "where is the service?" only once it knows ([#2027](https://github.com/mmogr/gglib/issues/2027)) ([2f1dfd4](https://github.com/mmogr/gglib/commit/2f1dfd4b414d4e191cb475a0451246245b2f5d44))
* **tauri:** the tray icon is black on Windows' light taskbar and white on its dark one ([#2051](https://github.com/mmogr/gglib/issues/2051)) ([370033e](https://github.com/mmogr/gglib/commit/370033e616eb4fd0e0a66b3d53081dafe4ac917d))
* **web:** a page that throws shows gglib's own screen, and the window lives ([#1989](https://github.com/mmogr/gglib/issues/1989)) ([e59bf70](https://github.com/mmogr/gglib/commit/e59bf70693c6fe2f96193f0af70a8dba8d86d49f))
* **web:** a reply stream that ends before its run is read again ([#2003](https://github.com/mmogr/gglib/issues/2003)) ([79a848a](https://github.com/mmogr/gglib/commit/79a848acba1e3dcfef6f12f5d3b3d6948823b697))
* **web:** a request to the service that is never answered ends ([#1996](https://github.com/mmogr/gglib/issues/1996)) ([12876d1](https://github.com/mmogr/gglib/commit/12876d1bd2078708261c38daee7ea0e30f00cbfc))
* **web:** every store reads the service again when the event stream opens, so a cold start fills them all ([#2011](https://github.com/mmogr/gglib/issues/2011)) ([d1a9f17](https://github.com/mmogr/gglib/commit/d1a9f174d70239af30ab4018808232e9a72bf557))
* **web:** the size picker no longer crashes the Windows app, and the frontend is tested in real browser engines ([#1992](https://github.com/mmogr/gglib/issues/1992)) ([3084100](https://github.com/mmogr/gglib/commit/3084100c805f7081b538e7f810f153f40369ab27))


### Documentation

* **readme:** Windows is tested, from the installer to a chat ([#2071](https://github.com/mmogr/gglib/issues/2071)) ([81fa332](https://github.com/mmogr/gglib/commit/81fa33253c75b481ad7f6808587ac10458b71a26))
* the README and the promise page say Windows is experimental ([#1964](https://github.com/mmogr/gglib/issues/1964)) ([608c5ca](https://github.com/mmogr/gglib/commit/608c5ca3a64d3a804768d2a054870ca2df00634b))


### Internal

* **app-services:** a test that reads the stand-in engines twice holds them ([#2070](https://github.com/mmogr/gglib/issues/2070)) ([4aeb125](https://github.com/mmogr/gglib/commit/4aeb125498b98494fbdb25f85a6ba07ea03e6d14))
* **cli:** the engine fixtures name the binaries as gglib looks for them on each OS ([#1977](https://github.com/mmogr/gglib/issues/1977)) ([3fb5e2e](https://github.com/mmogr/gglib/commit/3fb5e2eb5c1d9ad28d525904c3a5081f3393cdc5)), closes [#1970](https://github.com/mmogr/gglib/issues/1970)
* **engines:** the Windows leg of CLI Check installs and checks the pinned engines ([#1978](https://github.com/mmogr/gglib/issues/1978)) ([7b0de5e](https://github.com/mmogr/gglib/commit/7b0de5ec0da067afc35bee8ce4ee77af03e19b84)), closes [#1961](https://github.com/mmogr/gglib/issues/1961)
* **make:** setup-stable returns to the branch it started on ([#1957](https://github.com/mmogr/gglib/issues/1957)) ([bcfc646](https://github.com/mmogr/gglib/commit/bcfc6460611fd64cb60eb3cf7d0f919a37483360))
* **proc:** a stand-in program lets process tests run on every OS ([#1980](https://github.com/mmogr/gglib/issues/1980)) ([2456801](https://github.com/mmogr/gglib/commit/24568015f4d4c4ff8c62f63cbba01d2b1758a2ff))
* **release:** a stable branch follows each promoted release ([#1956](https://github.com/mmogr/gglib/issues/1956)) ([f6c7b98](https://github.com/mmogr/gglib/commit/f6c7b98a2edc60a22e64605699b0d069c5eab1d9))
* **release:** a test run can build one target ([#1979](https://github.com/mmogr/gglib/issues/1979)) ([2e42762](https://github.com/mmogr/gglib/commit/2e42762c7e16601925858a6a2f9535e2418e96ea)), closes [#1962](https://github.com/mmogr/gglib/issues/1962)
* **release:** each OS's built release is installed and asked one question before it publishes ([#2035](https://github.com/mmogr/gglib/issues/2035)) ([20ca5b9](https://github.com/mmogr/gglib/commit/20ca5b9f7e95c4ae1c63a618d3a725e6998b3b40))
* the Rust tests run on macOS and Windows, held to a list of known failures ([#1965](https://github.com/mmogr/gglib/issues/1965)) ([34a8b47](https://github.com/mmogr/gglib/commit/34a8b47a837fcaff170a6c810f5691d8aa0ea345)), closes [#1960](https://github.com/mmogr/gglib/issues/1960)
* thirteen tests that assumed Unix run on Windows too ([#1974](https://github.com/mmogr/gglib/issues/1974)) ([1ab88d2](https://github.com/mmogr/gglib/commit/1ab88d269576a77c08406a08d0559640d9c113fa))
* **windows:** gglib.exe links the C runtime statically and needs no Visual C++ runtime ([#2005](https://github.com/mmogr/gglib/issues/2005)) ([7a0b0e7](https://github.com/mmogr/gglib/commit/7a0b0e791e6cd9e0d88730e45d0f2c361112a39e))

## [0.37.0-rc.1](https://github.com/mmogr/gglib/compare/v0.36.0-rc.3...v0.37.0-rc.1) (2026-11-14)


### ⚠ BREAKING CHANGES

* **gui:** `/api/remote/status` `sharing` no longer carries the paired count; read `paired_line` for it.

### What gglib now does

* **agent:** a run that reaches its step limit gives its answer or asks for more steps ([#1951](https://github.com/mmogr/gglib/issues/1951)) ([ae13659](https://github.com/mmogr/gglib/commit/ae1365902c512bcf289212d905865a947615b640)), closes [#1944](https://github.com/mmogr/gglib/issues/1944)
* **gui:** the library's suggestion can be dismissed ([#1953](https://github.com/mmogr/gglib/issues/1953)) ([3234552](https://github.com/mmogr/gglib/commit/3234552d55ec76378ca56b5a50d0045f6bf28cc0))
* **gui:** the sidebar's places share one row, with an icon and a badge ([#1955](https://github.com/mmogr/gglib/issues/1955)) ([2b860d7](https://github.com/mmogr/gglib/commit/2b860d7a71f231c4645ebda2f9d99470ebe69a4d))


### What it stopped getting wrong

* **agent:** a run's history is pruned at its model's window, not at 180,000 characters ([#1949](https://github.com/mmogr/gglib/issues/1949)) ([3f03031](https://github.com/mmogr/gglib/commit/3f03031b6e54f0acc1610f6b4430c80b7515af5f)), closes [#1945](https://github.com/mmogr/gglib/issues/1945)
* **cli:** a question asked with --no-tools is told of no tool and no folder ([#1947](https://github.com/mmogr/gglib/issues/1947)) ([b339561](https://github.com/mmogr/gglib/commit/b33956172236e5c16b2268e5670705a5b1f2e8b6)), closes [#1942](https://github.com/mmogr/gglib/issues/1942)
* **web:** a toast with a long path wraps inside its box ([#1954](https://github.com/mmogr/gglib/issues/1954)) ([2638798](https://github.com/mmogr/gglib/commit/263879831b2c8d5a9bea8e90fb78c263fd8cd610))

## [0.36.0-rc.3](https://github.com/mmogr/gglib/compare/v0.36.0-rc.2...v0.36.0-rc.3) (2026-11-14)


### What gglib now does

* **core:** a model's tool flag is llama-server's own answer once it has launched ([#1941](https://github.com/mmogr/gglib/issues/1941)) ([fa464d9](https://github.com/mmogr/gglib/commit/fa464d998abe8592c3d84bce5d004aa608430510))


### Internal

* **core:** one guess says whether a model calls tools, and the tool-call format name goes ([#1939](https://github.com/mmogr/gglib/issues/1939)) ([1e97083](https://github.com/mmogr/gglib/commit/1e970837d5bb11d8da0fc844b4e64788b6f569a3))

## [0.36.0-rc.2](https://github.com/mmogr/gglib/compare/v0.36.0-rc.1...v0.36.0-rc.2) (2026-11-13)


### ⚠ BREAKING CHANGES

* **cli:** the promised list promises what it means ([#1937](https://github.com/mmogr/gglib/issues/1937))
* **cli:** a flag that would be dropped is refused by name ([#1936](https://github.com/mmogr/gglib/issues/1936))
* **cli:** q is the one name, chat keeps no sampling flags, and gui --dev, check-updates and serve --jinja take their settled shape ([#1935](https://github.com/mmogr/gglib/issues/1935))
* **proxy:** a non-streamed upstream error names its code as a streamed one does ([#1932](https://github.com/mmogr/gglib/issues/1932))

### What gglib now does

* **cli:** q is the one name, chat keeps no sampling flags, and gui --dev, check-updates and serve --jinja take their settled shape ([#1935](https://github.com/mmogr/gglib/issues/1935)) ([2e50328](https://github.com/mmogr/gglib/commit/2e503285f5ffdcd230020550ab4521feb2c0bea4))


### What it stopped getting wrong

* **cli:** a flag that would be dropped is refused by name ([#1936](https://github.com/mmogr/gglib/issues/1936)) ([92140d4](https://github.com/mmogr/gglib/commit/92140d4ac12af59b4fb248b49c950bb837b00229))
* **cli:** config paths and install.sh find the desktop app Linux releases called gglib-app ([#1933](https://github.com/mmogr/gglib/issues/1933)) ([93f589c](https://github.com/mmogr/gglib/commit/93f589cbca2e4b1afa245d63fdca94eab4edb769))
* **cli:** help, completions and config paths run without opening the library ([#1934](https://github.com/mmogr/gglib/issues/1934)) ([9bd2db0](https://github.com/mmogr/gglib/commit/9bd2db09588dde60edf310306756c92335eb586e))
* **cli:** the promised list promises what it means ([#1937](https://github.com/mmogr/gglib/issues/1937)) ([0305921](https://github.com/mmogr/gglib/commit/030592126af473539e7a43a86f2927057e5bd4fb))
* **proxy:** a non-streamed upstream error names its code as a streamed one does ([#1932](https://github.com/mmogr/gglib/issues/1932)) ([38b4e50](https://github.com/mmogr/gglib/commit/38b4e50c569795dff8992e2b1c382735f3e073d9))


### Documentation

* **adr:** a change to part of an ADR is a dated amendment, and the status lines say what the v1 arc reversed ([#1931](https://github.com/mmogr/gglib/issues/1931)) ([a50465b](https://github.com/mmogr/gglib/commit/a50465b8d3eb8626b285930038a251545ac9be2c))

## [0.36.0-rc.1](https://github.com/mmogr/gglib/compare/v0.35.0-rc.3...v0.36.0-rc.1) (2026-11-13)


### What gglib now does

* **agent:** a device's run waits for an agent slot instead of a 429 ([#1922](https://github.com/mmogr/gglib/issues/1922)) ([7c909ea](https://github.com/mmogr/gglib/commit/7c909ea0cfb0fa59de249355b93e0d825f7c9cc6)), closes [#1528](https://github.com/mmogr/gglib/issues/1528)
* **cli:** config paths and install.sh report every gglib on PATH and the desktop app ([#1923](https://github.com/mmogr/gglib/issues/1923)) ([9f3e501](https://github.com/mmogr/gglib/commit/9f3e5010135197856ee9b2c87bafbad423e18dd9))
* **runtime:** a launch's narration carries the fit its context was sized by ([#1924](https://github.com/mmogr/gglib/issues/1924)) ([6d1ad6b](https://github.com/mmogr/gglib/commit/6d1ad6bba40804eea5d67afdc678a635329273d0))


### Documentation

* **compat:** the promise names its CLI and settings list and its oldest library ([#1920](https://github.com/mmogr/gglib/issues/1920)) ([2609c74](https://github.com/mmogr/gglib/commit/2609c748aae95d915ec9a22a38b22d535830f02f))


### Internal

* **deps:** bump taiki-e/install-action ([#1917](https://github.com/mmogr/gglib/issues/1917)) ([0ea9ba1](https://github.com/mmogr/gglib/commit/0ea9ba1a3d829e735c3a1da45f95179c686148ee))

## [0.35.0-rc.3](https://github.com/mmogr/gglib/compare/v0.35.0-rc.2...v0.35.0-rc.3) (2026-11-13)


### ⚠ BREAKING CHANGES

* **proxy:** a streamed `/v1/chat/completions` reply is llama-server's own chunks.
    - Every chunk comes through one for one with all its fields: its `id`, a `created` that can change between chunks, `system_fingerprint`, the opening chunk with `delta.role: "assistant"` and `content: null`, and `timings`, `logprobs` and any other key it writes.
    - A chunk the proxy edits is written with its keys in alphabetical order. `model` still names the served model.
    - A client that sends `return_progress: true` gets llama-server's progress chunks as written, which carry `choices`. llama-server's `:` keep-alive comments pass through.
    - A mid-stream llama-server error keeps its whole object (`n_ctx` and the like), with `code` set to `"upstream_error"` unless upstream's code was a string.
    - A stream cut off without a finish no longer ends with a gglib-made `finish_reason: null` chunk. Tool calls held for repair on such a stream go out unrepaired.
    - gglib's own frames carry the reply's upstream `id` and its latest `created`.
    - Forwarded frames are larger, so a run's 8 MB log holds about 18% fewer frames.
    - gglib-core API: `SseEncoder::with_reading`, `parse_sse_frame` and `SseParseResult` are gone (use `sse::events_of` on the parsed JSON). `SseEncoder::encode` returns `None` for reasoning, prompt-progress, usage and upstream-error events.
* **proxy:** gglib no longer translates tool-call dialects; llama-server's own parsing is what clients get.
    - Tool-call markup llama-server doesn't parse (Qwen/Hermes `<tool_call>`, template-derived dialects) now reaches clients as `content`, streamed or not, with no `call_qwen_N`/`call_dialect_N` ids. A malformed call is no longer replaced by the "unparsed tool-call output" notice. Stray `<think>`/`</think>` tags in `content` are no longer removed. A tool-call stream that ends `finish_reason: "stop"` is no longer rewritten to `"tool_calls"`.
    - `tool_choice: "required"` or a named function is passed to llama-server as sent. It is no longer rewritten to `"none"` under a gglib grammar. Repair no longer judges a turn the client sent as `"required"`.
    - `GGLIB_DISABLE_GRAMMAR`, `GGLIB_DISABLE_DIALECT_PARSER` and `GGLIB_MAX_GRAMMAR_TOOL_CALLS` are ignored; unset them.
    - Dashboard: `recent_requests[].grammar_enforced`, the `constrained` intervention and `normalization_errors` are gone. `dialect_residue` scans the built-in markers only.
    - Agent runs: a reply cut off inside dialect markup is no longer `call_cut`, and the "LLM normalization issue" warning is gone.
    - Benchmark: the gglib arm no longer includes the grammar or parser, so its results can't be compared with earlier reports.
    - Library: opening a library with this build strips every `format:*` tag and drops the `dialect_spec` column, and the library becomes schema generation 8, which older gglib builds refuse. The backup taken before the upgrade (`<name>.gen<N>.bak`) is the way back. Detection no longer adds `format:*` tags.
    - Library API: gglib-core loses `DialectSpec`, `BodyCodec`, `EmissionProfile` and the rest of `domain::dialect`, the `normalize::tags` constants, `is_system_tag`, `Model`/`NewModel.dialect_spec`, `ModelSummary.dialect`, `GgufCapabilities.dialect` and `.extensions`, and `RetagDiff.spec_changed`. The retag response loses `specChanged`.
    - Output: the launch banner and the GUI's "Tool calls" row no longer name a dialect. `gglib model retag` no longer prints "dialect spec re-derived", and `gglib model add --reimport` says "Replaced: tags, capabilities."

### What gglib now does

* **proxy:** the proxy forwards llama-server's own stream frames ([#1918](https://github.com/mmogr/gglib/issues/1918)) ([2873479](https://github.com/mmogr/gglib/commit/2873479cf635b9742e9beb012f099da4b2c01431))


### What it stopped getting wrong

* **hf:** a repository's parameter count is not taken from its draft ([cc3a466](https://github.com/mmogr/gglib/commit/cc3a4660f9709b24b6f05e899ffb6753713e871c)), closes [#1740](https://github.com/mmogr/gglib/issues/1740)
* **hf:** search and the inspector say what a repository holds ([#1912](https://github.com/mmogr/gglib/issues/1912)) ([cc3a466](https://github.com/mmogr/gglib/commit/cc3a4660f9709b24b6f05e899ffb6753713e871c))
* **hf:** search lists only quantisations, each spelt one way ([cc3a466](https://github.com/mmogr/gglib/commit/cc3a4660f9709b24b6f05e899ffb6753713e871c)), closes [#1860](https://github.com/mmogr/gglib/issues/1860)


### Internal

* **benchmark:** agentic verdicts are served, not re-derived in the GUI ([12ff957](https://github.com/mmogr/gglib/commit/12ff95708b582bf0b11054bc56d47fd7ac31b9ae))
* **cli:** the promised commands, flags and settings keys are a checked-in list ([#1913](https://github.com/mmogr/gglib/issues/1913)) ([2784d5d](https://github.com/mmogr/gglib/commit/2784d5d022c7e3e98a4285be263454b47ca575e5))
* **core:** the unload sentence and sampling source labels are served ([12ff957](https://github.com/mmogr/gglib/commit/12ff95708b582bf0b11054bc56d47fd7ac31b9ae))
* **gui:** engine, verdict and unload sentences are served, not re-derived ([#1914](https://github.com/mmogr/gglib/issues/1914)) ([12ff957](https://github.com/mmogr/gglib/commit/12ff95708b582bf0b11054bc56d47fd7ac31b9ae))
* **hf:** the daemon always names the picked variant ([cc3a466](https://github.com/mmogr/gglib/commit/cc3a4660f9709b24b6f05e899ffb6753713e871c))
* **proxy:** gglib stops translating tool-call dialects ([#1916](https://github.com/mmogr/gglib/issues/1916)) ([acdba28](https://github.com/mmogr/gglib/commit/acdba283c35f2512b331cf76b4ca7b9d7d56fe70))
* **scripts:** remove the file-size check ([#1911](https://github.com/mmogr/gglib/issues/1911)) ([0b42c97](https://github.com/mmogr/gglib/commit/0b42c971a053e5b0918c5b44416a0b5eb8898916))
* **settings:** an engine's pin sentence is the status command's, served ([12ff957](https://github.com/mmogr/gglib/commit/12ff95708b582bf0b11054bc56d47fd7ac31b9ae))
* slot, duration, sharing and reach words are served ([#1915](https://github.com/mmogr/gglib/issues/1915)) ([812ac04](https://github.com/mmogr/gglib/commit/812ac04c6dde9931d8e93b0ac4b299c8c9a5e7cc)), closes [#1832](https://github.com/mmogr/gglib/issues/1832) [#1833](https://github.com/mmogr/gglib/issues/1833)

## [0.35.0-rc.2](https://github.com/mmogr/gglib/compare/v0.35.0-rc.1...v0.35.0-rc.2) (2026-11-12)


### ⚠ BREAKING CHANGES

* **proxy:** the proxy's cache-clear and shutdown refusals, a bad `X-Gglib-Session-Id`, unknown paths and methods, and unreadable path segments, queries and bodies now answer OpenAI's error object `{"error": {"message", "type", "code"}}` with a code, instead of a bare `{"error": "text"}`, plain text or an empty body. axum's 415 and 422 rejections are now 400 `invalid_request`.
* **proxy:** every gglib-own route moved from `/v1/<x>` to `/v1/gglib/<x>` (chats, attachments, models/{name}/load and /detail, images/drawing, proxy/status, proxy/cache/clear, proxy/shutdown, runs). `/v1/models`, `/v1/chat/completions`, `/v1/embeddings` and `/v1/images/generations` don't move. Update the laptop and the phone (ggchat) before the Mac: a device on the old paths can't reach a moved Mac.

### What gglib now does

* **agent:** a paired machine's refusal reaches a run as its code ([#1905](https://github.com/mmogr/gglib/issues/1905)) ([07802ce](https://github.com/mmogr/gglib/commit/07802ce4f5c28291766dfe64403917164da801d8)), closes [#1256](https://github.com/mmogr/gglib/issues/1256)
* **proxy:** /v1/models/{name} answers the model ([#1908](https://github.com/mmogr/gglib/issues/1908)) ([a659962](https://github.com/mmogr/gglib/commit/a65996279848186babe7ad2c5a44f0bff9b779e0))
* **proxy:** devices say their gglib version and what they serve ([#1902](https://github.com/mmogr/gglib/issues/1902)) ([46bc17a](https://github.com/mmogr/gglib/commit/46bc17a9bb6133c0ce5613553e145ba6764199fa))
* **proxy:** gglib's own routes live under /v1/gglib ([#1907](https://github.com/mmogr/gglib/issues/1907)) ([7be248a](https://github.com/mmogr/gglib/commit/7be248a263e5eba612a14bc16589d422cf2995f3))


### What it stopped getting wrong

* **cli:** model list and proxy trips size their columns to what they print ([#1903](https://github.com/mmogr/gglib/issues/1903)) ([70d5e26](https://github.com/mmogr/gglib/commit/70d5e26752426bbfa708d01b50945f7094f96bed))
* **proxy:** every proxy answer is OpenAI's error shape with a code ([#1909](https://github.com/mmogr/gglib/issues/1909)) ([097f60d](https://github.com/mmogr/gglib/commit/097f60d0ae646aa7e395fcde4d1352b2ec94d9a8))


### Internal

* **release:** a breaking change after 1.0.0 starts the next major ([#1904](https://github.com/mmogr/gglib/issues/1904)) ([87c48fe](https://github.com/mmogr/gglib/commit/87c48fed8d32b361fccb8587acfa00254122f6f4))

## [0.35.0-rc.1](https://github.com/mmogr/gglib/compare/v0.34.0-rc.1...v0.35.0-rc.1) (2026-11-12)


### ⚠ BREAKING CHANGES

* **proxy:** `gglib config set loop-guard-mode off|note|refuse` is now `gglib config set loop-guard true|false` (loopGuard on the wire). refuse is gone: a library that stored it is upgraded to the guard on. The trip log's mode column and LoopGuardTripDay.mode are gone.
* **cli:** flags are renamed or removed, and each short letter means one thing (`-c -f -m -n -o -p -q -s -v -y`). `--ctx-size` and `--context` are `--context-size`; `proxy --default-context` is `--default-context-size`; chat/q `--max-iterations` and `--max-parallel` are `--max-tool-iterations` and `--max-parallel-tools`. Removed: chat/q's twelve ignored sampling flags, `model download --skip-db` and `--token` (set `HF_TOKEN` for `--list-quants`), `config check-deps --setup-fast-downloads` (use `config fast-downloads enable`), `remote enable --allow-mcp` (use `mcp allow-remote`), `benchmark tune --apply-best` (use `--apply`), `model search --sort modified`, and install's `update` alias. Other short flags are long-only now (for example `q -Q` is `--quiet`, `model search -l` is `-n`). `mcp add` takes no `--type` or `--url`; stored SSE MCP servers are deleted on upgrade, and an MCP server's lifecycle is `eager` or `lazy`. `/api`: the download queue takes `quantization` only, start-server takes `id` only.
* **sampling:** the `agentic-sampling` settings key and the `GGLIB_DISABLE_AGENTIC_SAMPLING` switch are gone; drop them from scripts and environments. Tool turns are no longer capped at 0.3. To keep a lower temperature on them, set it in a profile, on the model or globally.
* **gui:** the desktop app is now gglib (gglib.app, program file gglib-gui). A manual macOS install leaves the old GGLib GUI.app behind: delete it. On Windows the app installs as gglib-gui (its install folder must not be gglib's data folder), beside the old GGLib GUI rather than over it: uninstall GGLib GUI. With Start at login on, the new app registers a login item of its own and the old one stays behind: remove the GGLib GUI entry once (macOS: ~/Library/LaunchAgents/GGLib GUI.plist; Linux: ~/.config/autostart/GGLib GUI.desktop; Windows: Startup apps), or the old app starts too. apt users run `sudo apt install gglib-gui` once, which replaces gg-lib-gui; dnf swaps it on upgrade. Data folders are keyed by com.gglib.gui and are untouched.
* **cli:** `gglib config settings <cmd>` is now `gglib config <cmd>`, and each `--flag value` of `settings set` is `set flag value` (`--default-image-model` is `set default-image-model-id`). `config default <model>` is `config set default-model-id <model>`, `--clear` is `config unset default-model-id`. `config models-dir set <path>` is `config set models-dir <path>`, `show` is `config show`, `prompt` and `--no-create` are gone. `config profile rm` is `config profile remove`.
* **daemon:** `gglib daemon run --share-lan` and `gglib web --share-lan` are removed, and the daemon no longer accepts the proxy's API key. Open the web page on the machine the daemon runs on, from the link `gglib web` prints. Other machines reach the models through the proxy (`gglib proxy --host 0.0.0.0`, which asks its key) or `gglib remote`. A client that sent the proxy key to `/api` must run as the owner on this machine, where it can read the daemon token.

### What gglib now does

* **cli:** every flag has one name, every short letter one meaning ([eeb66a9](https://github.com/mmogr/gglib/commit/eeb66a9a3584b823c847fbabb8d5e89c496a43ca))
* **cli:** settings are set by key with gglib config set ([#1893](https://github.com/mmogr/gglib/issues/1893)) ([ee24078](https://github.com/mmogr/gglib/commit/ee240782c4c46c7e5e433d0abedbc3a8edb3bd8d))
* **daemon:** the daemon listens on this machine only ([#1892](https://github.com/mmogr/gglib/issues/1892)) ([b083440](https://github.com/mmogr/gglib/commit/b083440dd4c0c385650ca45b2d252f9e8aef34b7))
* **gui:** the desktop app is called gglib ([#1894](https://github.com/mmogr/gglib/issues/1894)) ([19f44df](https://github.com/mmogr/gglib/commit/19f44df2df1f5f7149f975b06df5d3e3a939f52c))
* **proxy:** the loop guard is on or off ([#1901](https://github.com/mmogr/gglib/issues/1901)) ([66524d8](https://github.com/mmogr/gglib/commit/66524d8e649b616b7da0df9aeffd5993d8767f2a))
* **sampling:** tool turns keep the temperature the ladder resolved ([#1896](https://github.com/mmogr/gglib/issues/1896)) ([0f15fa8](https://github.com/mmogr/gglib/commit/0f15fa8c591f2c6755ae17d18a62a84c02dfda09))


### What it stopped getting wrong

* **core:** a chat keeps settings it can't read when one is changed ([#1900](https://github.com/mmogr/gglib/issues/1900)) ([f291be1](https://github.com/mmogr/gglib/commit/f291be1a67788d3944769078ae0c7df8329fe584))


### Internal

* **sampling:** a template's capabilities are read, never used to edit the request ([#1897](https://github.com/mmogr/gglib/issues/1897)) ([54842d7](https://github.com/mmogr/gglib/commit/54842d7e52476d27110f1bb156f7bb22d7aa6251))

## [0.34.0-rc.1](https://github.com/mmogr/gglib/compare/v0.33.1-rc.1...v0.34.0-rc.1) (2026-11-12)


### What gglib now does

* **db:** back up the library before an upgrade changes it ([#1887](https://github.com/mmogr/gglib/issues/1887)) ([fff6174](https://github.com/mmogr/gglib/commit/fff6174bcbb5e5ebf4d89c60164a91707e000f99))


### What it stopped getting wrong

* **db:** an edit keeps a stored model setting this build cannot read ([#1885](https://github.com/mmogr/gglib/issues/1885)) ([06c209e](https://github.com/mmogr/gglib/commit/06c209ef56313b0bf49ef6d305582e5321ce33f0))
* **paths:** the daemon stores the models folder the first time it starts ([#1886](https://github.com/mmogr/gglib/issues/1886)) ([efcdd3c](https://github.com/mmogr/gglib/commit/efcdd3c950b7616a2a7c223f1f9237ed82e5c8f5))


### Internal

* **db:** a library made by gglib 0.33.0 opens and reads back whole ([#1890](https://github.com/mmogr/gglib/issues/1890)) ([22c8f4c](https://github.com/mmogr/gglib/commit/22c8f4ca69b2e8b488cf832b28725b3f86aa36d7))
* **db:** one numbered list of migrations ([#1888](https://github.com/mmogr/gglib/issues/1888)) ([b2cd138](https://github.com/mmogr/gglib/commit/b2cd13889ea672a917cae8b91f73a0b88cb5649a))
* **frontend:** the library search tests wait for the pick to render ([#1891](https://github.com/mmogr/gglib/issues/1891)) ([4799a0d](https://github.com/mmogr/gglib/commit/4799a0dd1a7d3f9c64f7867837afe136254d2914))

## [0.33.1-rc.1](https://github.com/mmogr/gglib/compare/v0.33.0-rc.1...v0.33.1-rc.1) (2026-11-12)


### What it stopped getting wrong

* **fit:** size the KV cache per layer, so Gemma 4 fits 128K, not 16K ([#1882](https://github.com/mmogr/gglib/issues/1882)) ([e329c54](https://github.com/mmogr/gglib/commit/e329c543c39ff8f4ddbb49ab88bc3551035d0ac7))
* **gguf:** a stored header keeps per-layer lists, and a reimport refreshes it ([#1881](https://github.com/mmogr/gglib/issues/1881)) ([0d025a6](https://github.com/mmogr/gglib/commit/0d025a6fc3bf67abe19f0af9b0a4bf43fcd2a53e))
* **proxy:** a reply names the served model, and keep-alives don't hold a stalled reply open ([#1880](https://github.com/mmogr/gglib/issues/1880)) ([f5373e5](https://github.com/mmogr/gglib/commit/f5373e5c8167704e0a528431ce73f1893f9c4ecb))
* **proxy:** every reader of a stored key trims it, so a padded key admits ([#1879](https://github.com/mmogr/gglib/issues/1879)) ([9a0ac7e](https://github.com/mmogr/gglib/commit/9a0ac7e8e3a3e8ce8e6100f50e1a16eb02a3a3a0))


### Documentation

* say what a version promises ([#1878](https://github.com/mmogr/gglib/issues/1878)) ([0039a8d](https://github.com/mmogr/gglib/commit/0039a8d0476e64eed2b55ef62568e30dd8f0632f))

## [0.33.0-rc.1](https://github.com/mmogr/gglib/compare/v0.32.1-rc.1...v0.33.0-rc.1) (2026-11-10)


### ⚠ BREAKING CHANGES

* **models:** an unknown parameter count is stored and shown as unknown, not as 0.0B ([#1875](https://github.com/mmogr/gglib/issues/1875))
* **gguf:** a model's parameter count is its tensors', so a 177B MoE is no longer listed as 28672B ([#1873](https://github.com/mmogr/gglib/issues/1873))
* **models:** a one-file repository's download shows the header's type as its quantization ([#1874](https://github.com/mmogr/gglib/issues/1874))

### What it stopped getting wrong

* **gguf:** a model's parameter count is its tensors', so a 177B MoE is no longer listed as 28672B ([#1873](https://github.com/mmogr/gglib/issues/1873)) ([70aff41](https://github.com/mmogr/gglib/commit/70aff4123fc5000bf05fd1e3b2570819ce8228a5)), closes [#1870](https://github.com/mmogr/gglib/issues/1870)
* **models:** a one-file repository's download shows the header's type as its quantization ([#1874](https://github.com/mmogr/gglib/issues/1874)) ([4ffb065](https://github.com/mmogr/gglib/commit/4ffb0659e730a32cde883db2fe18961111fdab8e))
* **models:** an unknown parameter count is stored and shown as unknown, not as 0.0B ([#1875](https://github.com/mmogr/gglib/issues/1875)) ([563b19f](https://github.com/mmogr/gglib/commit/563b19f9bfa16edbbc0e64bf2854b8858c12693f)), closes [#1872](https://github.com/mmogr/gglib/issues/1872)

## [0.32.1-rc.1](https://github.com/mmogr/gglib/compare/v0.32.0-rc.1...v0.32.1-rc.1) (2026-11-10)


### Internal

* **deps:** bump the cargo and npm dependencies to the newest versions their ranges allow ([#1869](https://github.com/mmogr/gglib/issues/1869)) ([7ec1f1b](https://github.com/mmogr/gglib/commit/7ec1f1b35a3e9fc4df95ce91a1cb94eadf09bf48))
* **deps:** bump the cargo-compatible group across 1 directory with 13 updates ([#1867](https://github.com/mmogr/gglib/issues/1867)) ([2d2b11d](https://github.com/mmogr/gglib/commit/2d2b11db7a983edf9fdd0d269bc7dbbc602a05d7))
* **deps:** move llama.cpp's pin from b11960 to b12110 ([#1844](https://github.com/mmogr/gglib/issues/1844)) ([1f75dfe](https://github.com/mmogr/gglib/commit/1f75dfe3b91b7f96adb84297e160524da719f88a))

## [0.32.0-rc.1](https://github.com/mmogr/gglib/compare/v0.31.0-rc.9...v0.32.0-rc.1) (2026-11-09)


### ⚠ BREAKING CHANGES

* **runtime:** the admission paths no chat turn uses are gone, and one token is singular ([#1865](https://github.com/mmogr/gglib/issues/1865))

### Documentation

* **cli:** every snippet is recorded again from the code as it is ([#1862](https://github.com/mmogr/gglib/issues/1862)) ([49e970d](https://github.com/mmogr/gglib/commit/49e970d0c3b91aedf40c41d8204d41515a652a78))


### Internal

* **runtime:** the admission paths no chat turn uses are gone, and one token is singular ([#1865](https://github.com/mmogr/gglib/issues/1865)) ([97b5c27](https://github.com/mmogr/gglib/commit/97b5c27f667e2576467d5c9e0d751c9c629d9a6d))

## [0.31.0-rc.9](https://github.com/mmogr/gglib/compare/v0.31.0-rc.8...v0.31.0-rc.9) (2026-11-09)


### ⚠ BREAKING CHANGES

* **agent:** the old door is gone ([#1858](https://github.com/mmogr/gglib/issues/1858))
* **gui:** sending loads the model; the read-only lock is gone ([#1856](https://github.com/mmogr/gglib/issues/1856))
* **cli:** gglib chat and q are clients of the door ([#1855](https://github.com/mmogr/gglib/issues/1855))
* **agent:** every chat turn goes through the endpoint ([#1854](https://github.com/mmogr/gglib/issues/1854))
* **gui:** the GUI sends a turn, and gglib decides the rest ([#1847](https://github.com/mmogr/gglib/issues/1847))

### What gglib now does

* **agent:** every chat turn goes through the endpoint ([#1854](https://github.com/mmogr/gglib/issues/1854)) ([f76dabb](https://github.com/mmogr/gglib/commit/f76dabb9602c5926181a9fea86dec8d44135badf))
* **cli:** gglib chat and q are clients of the door ([#1855](https://github.com/mmogr/gglib/issues/1855)) ([3f54a78](https://github.com/mmogr/gglib/commit/3f54a7850bc38cdb5c5332df1c1042d5c55d8b46))
* **core:** engine, tool server, download and folder states speak Rust's words ([#1850](https://github.com/mmogr/gglib/issues/1850)) ([b651f69](https://github.com/mmogr/gglib/commit/b651f69beefc51e366ec98e8b3b080c626080e5e))
* **core:** the fit sentence is Rust's, and model explain prints it ([#1848](https://github.com/mmogr/gglib/issues/1848)) ([6ed8c8b](https://github.com/mmogr/gglib/commit/6ed8c8b581b8da66c92e2c4b49daab152efa12f8))
* **gui:** a chat's tools and limits are saved, not kept in the page ([#1853](https://github.com/mmogr/gglib/issues/1853)) ([010c5e2](https://github.com/mmogr/gglib/commit/010c5e2283a06f32dc2ef534e2b8937257cbbb34))
* **gui:** rows answer the arrow keys, and the launch line copies as a command ([#1846](https://github.com/mmogr/gglib/issues/1846)) ([0caa087](https://github.com/mmogr/gglib/commit/0caa087af154159f6382b8983961e0ddf32e3f49))
* **gui:** sending loads the model; the read-only lock is gone ([#1856](https://github.com/mmogr/gglib/issues/1856)) ([ebae746](https://github.com/mmogr/gglib/commit/ebae746cfc85d6853dd48f758b0226d8f95d6b56))
* **gui:** the GUI sends a turn, and gglib decides the rest ([#1847](https://github.com/mmogr/gglib/issues/1847)) ([e1aca48](https://github.com/mmogr/gglib/commit/e1aca48f6128356b64fd95144c05ae27066f56ef))
* **proxy:** the rate and cache figures are Rust's, and the CLI prints them ([#1859](https://github.com/mmogr/gglib/issues/1859)) ([062c495](https://github.com/mmogr/gglib/commit/062c4956c7120fbf96ad1dac0d4a75af85bc254d))


### What it stopped getting wrong

* **models:** verify and the inspector say one verdict, from Rust ([#1849](https://github.com/mmogr/gglib/issues/1849)) ([d1bae58](https://github.com/mmogr/gglib/commit/d1bae586023b11be460fe60fb650ba4f6f0fef2b))
* **proxy:** a pinned endpoint names its model by id, and every match on the pin uses it ([#1857](https://github.com/mmogr/gglib/issues/1857)) ([7a2338d](https://github.com/mmogr/gglib/commit/7a2338dc4b81084eb1efeb90708415c2e67c4ee5))


### Internal

* **agent:** the old door is gone ([#1858](https://github.com/mmogr/gglib/issues/1858)) ([3722252](https://github.com/mmogr/gglib/commit/372225223fc2f4db553fcbca7e3f832d57a947b3))

## [0.31.0-rc.8](https://github.com/mmogr/gglib/compare/v0.31.0-rc.7...v0.31.0-rc.8) (2026-11-08)


### What it stopped getting wrong

* **chats:** a model is found by its id, and one this machine does not hold says so ([#1841](https://github.com/mmogr/gglib/issues/1841)) ([1b44152](https://github.com/mmogr/gglib/commit/1b44152d44edfad14d5a21187bcde03fb9233594))
* **gui:** no more overlapping text in the inspector, a library that fits a narrow window, and no wordmark under the Mac window buttons ([#1840](https://github.com/mmogr/gglib/issues/1840)) ([30697f7](https://github.com/mmogr/gglib/commit/30697f7663edce03720f8bff8ef0eb16af7ea08e))

## [0.31.0-rc.7](https://github.com/mmogr/gglib/compare/v0.31.0-rc.6...v0.31.0-rc.7) (2026-11-08)


### What gglib now does

* **agent:** the turn handler serves this machine's chats too ([#1835](https://github.com/mmogr/gglib/issues/1835)) ([d056e59](https://github.com/mmogr/gglib/commit/d056e59d5ba52f36cd5484e7d6c5aade0eeb38f4))
* **app-services:** local and paired chat dial one door ([#1825](https://github.com/mmogr/gglib/issues/1825)) ([a3c6cd1](https://github.com/mmogr/gglib/commit/a3c6cd14fd1e0acdfe8be1ddbfddfadd621d3ac2))
* **chats:** a conversation's model, tools and limits can be set over HTTP ([#1827](https://github.com/mmogr/gglib/issues/1827)) ([b6f1a0b](https://github.com/mmogr/gglib/commit/b6f1a0bc5fe6f6e45b82df1d897265903c670c20))
* **gui:** a redrawn app icon that macOS 26 shows full size, and a tray icon from it ([#1837](https://github.com/mmogr/gglib/issues/1837)) ([9449d55](https://github.com/mmogr/gglib/commit/9449d55548022c297b564af5b83de6b26b4da9fe))
* **gui:** one way to say a load failed or a copy worked, and the picker says what is loaded ([#1836](https://github.com/mmogr/gglib/issues/1836)) ([cd69255](https://github.com/mmogr/gglib/commit/cd69255e7fb01d4cd976537b38d6c26c1fad981c))
* **gui:** the endpoint dot blinks per request, and Diagnostics opens on Live from the menu too ([#1824](https://github.com/mmogr/gglib/issues/1824)) ([dc14362](https://github.com/mmogr/gglib/commit/dc143629d98ffea09ad87b80b84e8aa062b31236))

## [0.31.0-rc.6](https://github.com/mmogr/gglib/compare/v0.31.0-rc.5...v0.31.0-rc.6) (2026-11-07)


### What gglib now does

* **gui:** the tray's Start gglib starts gglib ([#1819](https://github.com/mmogr/gglib/issues/1819)) ([a3449ac](https://github.com/mmogr/gglib/commit/a3449ac03d78fb5ecf1592093e1bf19778269261))


### Documentation

* the screenshots and prose name the new screens ([#1822](https://github.com/mmogr/gglib/issues/1822)) ([651ff25](https://github.com/mmogr/gglib/commit/651ff2574a47af91416ec9d40074fb7f6fb2eeb7))


### Internal

* **gui:** setup's build poll is counted after its cleanup has run ([#1820](https://github.com/mmogr/gglib/issues/1820)) ([50640c9](https://github.com/mmogr/gglib/commit/50640c90e2c12050581479875d9ba4780754045b))
* **release:** the release PR's numbers open their pages ([#1823](https://github.com/mmogr/gglib/issues/1823)) ([ee45671](https://github.com/mmogr/gglib/commit/ee4567121adc3435e6224176c818f06af616c05e))

## [0.31.0-rc.5](https://github.com/mmogr/gglib/compare/v0.31.0-rc.4...v0.31.0-rc.5) (2026-11-07)


### ⚠ BREAKING CHANGES

* **gui:** tool servers are rows with one sheet to add them ([#1818](https://github.com/mmogr/gglib/issues/1818))
* **tauri:** the app and tray menus speak the new vocabulary ([#1813](https://github.com/mmogr/gglib/issues/1813))
* **gui:** engines are rows, and About can stop gglib ([#1814](https://github.com/mmogr/gglib/issues/1814))
* **gui:** diagnostics holds the live numbers, logs, benchmarks and system checks ([#1812](https://github.com/mmogr/gglib/issues/1812))
* **gui:** one sheet views, fixes and redraws a picture ([#1808](https://github.com/mmogr/gglib/issues/1808))
* **gui:** a reply folds its thinking and tool calls, and shows its figures on hover ([#1807](https://github.com/mmogr/gglib/issues/1807))
* **gui:** the composer has one + menu, chips only when set, and a labelled Thinking toggle ([#1806](https://github.com/mmogr/gglib/issues/1806))
* **gui:** setup is five steps that end with a proven endpoint ([#1811](https://github.com/mmogr/gglib/issues/1811))
* **gui:** settings is a place with six sections that save as you go ([#1805](https://github.com/mmogr/gglib/issues/1805))
* **gui:** the tray shows the endpoint, what is loaded, and devices ([#1804](https://github.com/mmogr/gglib/issues/1804))
* **gui:** chats live in the sidebar and a chat is a place ([#1802](https://github.com/mmogr/gglib/issues/1802))

### What gglib now does

* **gui:** a reply folds its thinking and tool calls, and shows its figures on hover ([#1807](https://github.com/mmogr/gglib/issues/1807)) ([e03faf0](https://github.com/mmogr/gglib/commit/e03faf0c0924c671b480a11866bf347c1ecac778))
* **gui:** chats live in the sidebar and a chat is a place ([#1802](https://github.com/mmogr/gglib/issues/1802)) ([fffb8b0](https://github.com/mmogr/gglib/commit/fffb8b003cfa739e48d983f0f2cfad6efe7387c5))
* **gui:** diagnostics holds the live numbers, logs, benchmarks and system checks ([#1812](https://github.com/mmogr/gglib/issues/1812)) ([b2ce3a5](https://github.com/mmogr/gglib/commit/b2ce3a5e3804467ca3a8742dbbe01d3ef7085d65))
* **gui:** engines are rows, and About can stop gglib ([#1814](https://github.com/mmogr/gglib/issues/1814)) ([0fc71f2](https://github.com/mmogr/gglib/commit/0fc71f2c44f056e5e07328241d8e9c0b1c1f40e1))
* **gui:** one sheet views, fixes and redraws a picture ([#1808](https://github.com/mmogr/gglib/issues/1808)) ([09db379](https://github.com/mmogr/gglib/commit/09db379f002c936e642ea4b29b09ffa42fd73311))
* **gui:** settings is a place with six sections that save as you go ([#1805](https://github.com/mmogr/gglib/issues/1805)) ([c198781](https://github.com/mmogr/gglib/commit/c198781d3f387bb92c7fd4511f923ba04d675850))
* **gui:** setup is five steps that end with a proven endpoint ([#1811](https://github.com/mmogr/gglib/issues/1811)) ([4014809](https://github.com/mmogr/gglib/commit/4014809ef5375b3e7acb0db738c2fbbc79c9a734))
* **gui:** the composer has one + menu, chips only when set, and a labelled Thinking toggle ([#1806](https://github.com/mmogr/gglib/issues/1806)) ([54e812d](https://github.com/mmogr/gglib/commit/54e812de274ffcf48f1f6df100f689df58d7a109))
* **gui:** the tray shows the endpoint, what is loaded, and devices ([#1804](https://github.com/mmogr/gglib/issues/1804)) ([5aaa243](https://github.com/mmogr/gglib/commit/5aaa243eee9e947bd9ad5cc5c51b086b059976f2))
* **gui:** tool servers are rows with one sheet to add them ([#1818](https://github.com/mmogr/gglib/issues/1818)) ([2be2267](https://github.com/mmogr/gglib/commit/2be226786e5d5f5ff4b713a349ce7288ba0397ac))
* **tauri:** the app and tray menus speak the new vocabulary ([#1813](https://github.com/mmogr/gglib/issues/1813)) ([43ed21e](https://github.com/mmogr/gglib/commit/43ed21e73667f44e75cf1996eff900e4dcf4575a))


### What it stopped getting wrong

* **cli:** gglib model explain says what a load would unload ([#1815](https://github.com/mmogr/gglib/issues/1815)) ([539d871](https://github.com/mmogr/gglib/commit/539d87114556b2c3754fd2dfa0bf25d0abbc2a61)), closes [#1809](https://github.com/mmogr/gglib/issues/1809)
* **downloads:** the download queue size is read when the daemon starts, and a CLI write reaches it ([#1816](https://github.com/mmogr/gglib/issues/1816)) ([414f3dc](https://github.com/mmogr/gglib/commit/414f3dc83d5ae8dca5f4d3bf3b84ff280f0b3a9a)), closes [#1810](https://github.com/mmogr/gglib/issues/1810)

## [0.31.0-rc.4](https://github.com/mmogr/gglib/compare/v0.31.0-rc.3...v0.31.0-rc.4) (2026-11-07)


### ⚠ BREAKING CHANGES

* **gui:** devices have a page: share this Mac, paired devices, use another machine ([#1800](https://github.com/mmogr/gglib/issues/1800))
* **gui:** the endpoint has a page: its address, what is loaded and how, and who uses it ([#1798](https://github.com/mmogr/gglib/issues/1798))
* **cli:** a piped "y" (`yes | gglib serve …`) no longer accepts the install; use a terminal, `gglib up --yes`, or `gglib config llama install`.

### What gglib now does

* **gui:** devices have a page: share this Mac, paired devices, use another machine ([#1800](https://github.com/mmogr/gglib/issues/1800)) ([9dd7d3c](https://github.com/mmogr/gglib/commit/9dd7d3ceebbefa6a524f067e21d3611b6a26b711))
* **gui:** Load a model… is a palette on the endpoint page ([#1799](https://github.com/mmogr/gglib/issues/1799)) ([4c5fdce](https://github.com/mmogr/gglib/commit/4c5fdce3ed21f267ba3d1f923e69d025a1d1d752))
* **gui:** the endpoint has a page: its address, what is loaded and how, and who uses it ([#1798](https://github.com/mmogr/gglib/issues/1798)) ([e876a06](https://github.com/mmogr/gglib/commit/e876a06732d7134080975d0054999e75e065c48e))


### What it stopped getting wrong

* **cli:** gglib model load asks about an engine update only on a terminal ([#1796](https://github.com/mmogr/gglib/issues/1796)) ([531c23d](https://github.com/mmogr/gglib/commit/531c23d96076c3b377bd2a390a263b8f42fa8ef0))

## [0.31.0-rc.3](https://github.com/mmogr/gglib/compare/v0.31.0-rc.2...v0.31.0-rc.3) (2026-11-07)


### ⚠ BREAKING CHANGES

* **gui:** the inspector also holds a far model, a Hugging Face repo, and a loaded model's log ([#1795](https://github.com/mmogr/gglib/issues/1795))
* **gui:** verify and update results appear in Details ([#1794](https://github.com/mmogr/gglib/issues/1794))
* **gui:** Load with options is a sheet, and the Serve modal is gone ([#1792](https://github.com/mmogr/gglib/issues/1792))
* **gui:** the inspector says how a model runs and keeps the rest under Details ([#1791](https://github.com/mmogr/gglib/issues/1791))

### What gglib now does

* **gui:** Load with options is a sheet, and the Serve modal is gone ([#1792](https://github.com/mmogr/gglib/issues/1792)) ([cf9a3a8](https://github.com/mmogr/gglib/commit/cf9a3a89f68e06a7ce9f05a65945c09a1676eadb))
* **gui:** the inspector also holds a far model, a Hugging Face repo, and a loaded model's log ([#1795](https://github.com/mmogr/gglib/issues/1795)) ([3988ea7](https://github.com/mmogr/gglib/commit/3988ea70f1766038a442480dc8736b70376368e0))
* **gui:** the inspector says how a model runs and keeps the rest under Details ([#1791](https://github.com/mmogr/gglib/issues/1791)) ([a0d720f](https://github.com/mmogr/gglib/commit/a0d720f7fb4ce6e15107e39413683953edd96474))
* **gui:** verify and update results appear in Details ([#1794](https://github.com/mmogr/gglib/issues/1794)) ([a70c815](https://github.com/mmogr/gglib/commit/a70c8158caeff6680976cf03a13ec3dcc7964292))

## [0.31.0-rc.2](https://github.com/mmogr/gglib/compare/v0.31.0-rc.1...v0.31.0-rc.2) (2026-11-07)


### ⚠ BREAKING CHANGES

* **gui:** one search finds your models, then Hugging Face on Enter ([#1790](https://github.com/mmogr/gglib/issues/1790))
* **gui:** the library is groups of rows, and downloads are rows ([#1789](https://github.com/mmogr/gglib/issues/1789))

### What gglib now does

* **gui:** one search finds your models, then Hugging Face on Enter ([#1790](https://github.com/mmogr/gglib/issues/1790)) ([8705103](https://github.com/mmogr/gglib/commit/87051038688fdfc4d3481212f923447bdc407827))
* **gui:** the library is groups of rows, and downloads are rows ([#1789](https://github.com/mmogr/gglib/issues/1789)) ([aa925e3](https://github.com/mmogr/gglib/commit/aa925e36a3a73d91fb72215b57bf4e38f8efbb6c))
* **models:** every library model says its size on disk ([#1788](https://github.com/mmogr/gglib/issues/1788)) ([839c4a0](https://github.com/mmogr/gglib/commit/839c4a0b1d48fdd14ad2264d674c67af8d3dda9f))


### What it stopped getting wrong

* **app-services:** the pin and the image refusal are tested, and each key fn keeps its own doc ([#1786](https://github.com/mmogr/gglib/issues/1786)) ([0b18efb](https://github.com/mmogr/gglib/commit/0b18efbe18bebd8c8cddcd4db791cb4f4c11488f))


### Internal

* **contracts:** the committed recording names the help's flags ([#1782](https://github.com/mmogr/gglib/issues/1782)) ([3b21ffd](https://github.com/mmogr/gglib/commit/3b21ffd98c54ab3b73635d9a5b269efa4ab7c160))
* **deps:** update huggingface-hub requirement ([#1754](https://github.com/mmogr/gglib/issues/1754)) ([87c5d62](https://github.com/mmogr/gglib/commit/87c5d62bf0ce72ee750fce62538992af1e285dd8))
* **gate:** CI Success names the job a skip waited on, and says a cancel can be a timeout ([#1783](https://github.com/mmogr/gglib/issues/1783)) ([3904009](https://github.com/mmogr/gglib/commit/3904009dde3a17613c0034cdb33703b1d9296a6c))
* **prelude:** apt fetches from archive.ubuntu.com when the Azure mirror is slow ([#1781](https://github.com/mmogr/gglib/issues/1781)) ([ecac476](https://github.com/mmogr/gglib/commit/ecac476e2c880f46e1bb1de23fe782ed2c3eeda8))

## [0.31.0-rc.1](https://github.com/mmogr/gglib/compare/v0.30.1-rc.1...v0.31.0-rc.1) (2026-11-06)


### ⚠ BREAKING CHANGES

* **app-services:** client recipes and the proof request belong to the daemon ([#1779](https://github.com/mmogr/gglib/issues/1779))
* **gui:** a sidebar names the library, the endpoint and devices; the header is gone ([#1777](https://github.com/mmogr/gglib/issues/1777))
* **models:** templates and speculative decoding are a model's own defaults ([#1764](https://github.com/mmogr/gglib/issues/1764))
* **app-services:** model explain says the launch it would make: argv, each flag's source, and the fit ([#1762](https://github.com/mmogr/gglib/issues/1762))
* **gui:** the main window's screens are addresses; `gglib web`'s link and a reload land on the place the address names, and the desktop app's asset paths are absolute.
* **settings:** `gglib proxy --host` and `gglib serve --host` default to the stored `proxy_host` (loopback until set) rather than always to loopback; the desktop app's per-run connection options are removed in favour of the settings.
* **gui:** the accent is ink; amber means attention ([#1751](https://github.com/mmogr/gglib/issues/1751))
* **gui:** four type sizes, status hues apart, nothing pulses ([#1750](https://github.com/mmogr/gglib/issues/1750))
* **runtime:** every load and unload is announced, whoever caused it ([#1761](https://github.com/mmogr/gglib/issues/1761))
* **hf:** every variant says whether it fits this machine ([#1765](https://github.com/mmogr/gglib/issues/1765))
* **proxy:** `GET /api/proxy/status` (and a start's or stop's answer) no longer carries `current_model` or `model_port`.
* **core:** the state words are written once ([#1759](https://github.com/mmogr/gglib/issues/1759))

### What gglib now does

* **app-services:** client recipes and the proof request belong to the daemon ([#1779](https://github.com/mmogr/gglib/issues/1779)) ([694fc0b](https://github.com/mmogr/gglib/commit/694fc0b5ae1f9101745b969bc3717e618e0deeb5))
* **app-services:** model explain says the launch it would make: argv, each flag's source, and the fit ([#1762](https://github.com/mmogr/gglib/issues/1762)) ([80b4115](https://github.com/mmogr/gglib/commit/80b4115baf222bc8f30b33be7af80ced45db1481))
* **cli:** gglib model load and unload ([#1769](https://github.com/mmogr/gglib/issues/1769)) ([8f0f4ad](https://github.com/mmogr/gglib/commit/8f0f4ad7fe3d9007d3ce26519d99698fde94ae76))
* **core:** the state words are written once ([#1759](https://github.com/mmogr/gglib/issues/1759)) ([7e394f5](https://github.com/mmogr/gglib/commit/7e394f5052b515c514a4e89ab4a333fae5e19d9b))
* **gui:** a sidebar names the library, the endpoint and devices; the header is gone ([#1777](https://github.com/mmogr/gglib/issues/1777)) ([48f57c5](https://github.com/mmogr/gglib/commit/48f57c58df3453c257e999b46473085f2a6f366f))
* **gui:** every screen has a URL ([#1774](https://github.com/mmogr/gglib/issues/1774)) ([3ff4c28](https://github.com/mmogr/gglib/commit/3ff4c2831ca94d8d8b1f8be49ee056394b293cb1))
* **gui:** four type sizes, status hues apart, nothing pulses ([#1750](https://github.com/mmogr/gglib/issues/1750)) ([3859ad7](https://github.com/mmogr/gglib/commit/3859ad72505b85b9a9b865f6a2ad5d92f2f74522))
* **gui:** the accent is ink; amber means attention ([#1751](https://github.com/mmogr/gglib/issues/1751)) ([78835b1](https://github.com/mmogr/gglib/commit/78835b148e843d3650dbe27fb0f90514861b1133))
* **hf:** every variant says whether it fits this machine ([#1765](https://github.com/mmogr/gglib/issues/1765)) ([f763819](https://github.com/mmogr/gglib/commit/f76381904e7f8d02e3fbdef580898b08198fa5b6))
* **models:** templates and speculative decoding are a model's own defaults ([#1764](https://github.com/mmogr/gglib/issues/1764)) ([75c69e1](https://github.com/mmogr/gglib/commit/75c69e17a9d5e8589b4db568c011d55b51a4f889))
* **models:** the id a client sends is stated once, and a ref is shown whole ([#1766](https://github.com/mmogr/gglib/issues/1766)) ([2ad6804](https://github.com/mmogr/gglib/commit/2ad68045b2a814bd247275ae9fc277f1c99ea3d9))
* **proxy:** each loaded model says how it was launched and what it is doing; the second slot says how much room is left ([#1778](https://github.com/mmogr/gglib/issues/1778)) ([9aab47f](https://github.com/mmogr/gglib/commit/9aab47f5fe21c2c377821195e6f454cd8f93cb22))
* **proxy:** proxy status says its address and whether it needs a key ([#1768](https://github.com/mmogr/gglib/issues/1768)) ([e56dc55](https://github.com/mmogr/gglib/commit/e56dc55a935d7b439b40fa82fc67b13d75011002))
* **proxy:** the request ledger says what gglib did to each request ([#1770](https://github.com/mmogr/gglib/issues/1770)) ([46899db](https://github.com/mmogr/gglib/commit/46899dbeeb2630a09e80929ec009056a1006b651))
* **settings:** the endpoint's bind address, allowed hosts and on-disk prompt cache are settings ([#1771](https://github.com/mmogr/gglib/issues/1771)) ([661cf47](https://github.com/mmogr/gglib/commit/661cf47408371436c30195bcf5199933477aa0ea))


### What it stopped getting wrong

* **runtime:** every load and unload is announced, whoever caused it ([#1761](https://github.com/mmogr/gglib/issues/1761)) ([28ec436](https://github.com/mmogr/gglib/commit/28ec436a05cedab170af148d37a4b8a700eb2291))


### Internal

* **deps:** bump @vitejs/plugin-react ([#1756](https://github.com/mmogr/gglib/issues/1756)) ([5d5cf45](https://github.com/mmogr/gglib/commit/5d5cf45be26f84e750a74d69beae2ed6996cfbc8))
* **deps:** bump globals from 17.13.0 to 17.14.0 in the eslint group ([#1755](https://github.com/mmogr/gglib/issues/1755)) ([1cd9f3a](https://github.com/mmogr/gglib/commit/1cd9f3a3b0a747d9b07980544f3255f20a5f85eb))
* **deps:** bump knip from 6.44.0 to 6.44.1 in the npm-compatible group ([#1745](https://github.com/mmogr/gglib/issues/1745)) ([c4455d1](https://github.com/mmogr/gglib/commit/c4455d1098393ca7f49308a5229c8424f5e942f5))
* **deps:** bump taiki-e/install-action ([#1757](https://github.com/mmogr/gglib/issues/1757)) ([e190fb4](https://github.com/mmogr/gglib/commit/e190fb4adc5cfc2f2e2b357157357984e86d85ee))
* **deps:** bump the cargo-compatible group with 6 updates ([#1758](https://github.com/mmogr/gglib/issues/1758)) ([f4bb333](https://github.com/mmogr/gglib/commit/f4bb33353827e7aec1e827e3f65ac72690be1954))
* **deps:** update hf-xet requirement in /crates/gglib-download/scripts ([#1752](https://github.com/mmogr/gglib/issues/1752)) ([536da86](https://github.com/mmogr/gglib/commit/536da86afb874af5bb7d574e5ccbb705473cae2e))
* **gui:** one model registry and one dashboard stream ([#1773](https://github.com/mmogr/gglib/issues/1773)) ([cbd3abe](https://github.com/mmogr/gglib/commit/cbd3abeefdf32acbe8948b39b8963af5b1f2f796))
* **gui:** the readers the contracts pin live in src/readings ([#1772](https://github.com/mmogr/gglib/issues/1772)) ([52f5925](https://github.com/mmogr/gglib/commit/52f5925d9772d29656f3d8bb25f3905875a709cf))
* **release:** the release PR proposes the right candidate without a Release-As line ([#1748](https://github.com/mmogr/gglib/issues/1748)) ([023b0a3](https://github.com/mmogr/gglib/commit/023b0a30ae34d83306d414fd2a64ad960d3d080f)), closes [#1747](https://github.com/mmogr/gglib/issues/1747)

## [0.30.1-rc.1](https://github.com/mmogr/gglib/compare/v0.30.0-rc.3...v0.30.1-rc.1) (2026-11-03)


### What it stopped getting wrong

* **release:** the Fedora install check disables the Cisco repository by id ([#1742](https://github.com/mmogr/gglib/issues/1742)) ([ec67898](https://github.com/mmogr/gglib/commit/ec67898624fd4de504a6b8e5e5f32176f2a986ae))

## [0.30.0-rc.3](https://github.com/mmogr/gglib/compare/v0.30.0-rc.2...v0.30.0-rc.3) (2026-11-02)


### ⚠ BREAKING CHANGES

* **core:** `gglib_core::Quantization`, `gglib_core::download::Quantization`, `gglib_download::Quantization` and `DownloadError::InvalidQuantization` are removed.
* **core:** a file's role is never read from its name ([#1737](https://github.com/mmogr/gglib/issues/1737))
* **download:** with no quant asked, the largest quantized variant that fits ([#1736](https://github.com/mmogr/gglib/issues/1736))
* **hf:** a repository's variants are shard sets named as their uploader named them ([#1735](https://github.com/mmogr/gglib/issues/1735))
* **db:** models store the header's type and bits per weight ([#1734](https://github.com/mmogr/gglib/issues/1734))

### What gglib now does

* **contracts:** the help reading names the flags ([#1725](https://github.com/mmogr/gglib/issues/1725)) ([14473ff](https://github.com/mmogr/gglib/commit/14473ff7adb846d6caf1f51762aed67d7114554f))
* **db:** models store the header's type and bits per weight ([#1734](https://github.com/mmogr/gglib/issues/1734)) ([cd83837](https://github.com/mmogr/gglib/commit/cd83837c51611f4da21fb6c19bef6c695f230175))
* **download:** with no quant asked, the largest quantized variant that fits ([#1736](https://github.com/mmogr/gglib/issues/1736)) ([630ebd5](https://github.com/mmogr/gglib/commit/630ebd5ef37e2bae7e0d85bcdbfa54619bd526b6))
* **engine-pins:** the pin body reads upstream against gglib's own features ([#1728](https://github.com/mmogr/gglib/issues/1728)) ([a52304e](https://github.com/mmogr/gglib/commit/a52304e6c1fc127fe6533f5fc8a2805810b5860c))
* **hf:** a repository's variants are shard sets named as their uploader named them ([#1735](https://github.com/mmogr/gglib/issues/1735)) ([e39af94](https://github.com/mmogr/gglib/commit/e39af94355cadfbfb9e8eb760c159676de203861))
* **images:** a model is drawn by its variant, read from its file name ([#1717](https://github.com/mmogr/gglib/issues/1717)) ([5155326](https://github.com/mmogr/gglib/commit/5155326caffc249bf8ade1fdde62e151002c4e67))
* **models:** gglib knows FLUX.2 klein ([#1720](https://github.com/mmogr/gglib/issues/1720)) ([4956942](https://github.com/mmogr/gglib/commit/49569429e864efe9ae2b1442f85b77ec59e977ff))
* **models:** gglib knows FLUX.3 Image Klein ([#1718](https://github.com/mmogr/gglib/issues/1718)) ([050c19b](https://github.com/mmogr/gglib/commit/050c19b48db1237c35d98f78f2e5488b2771fe9c))


### What it stopped getting wrong

* **engine-pins:** the pin body lists stable-diffusion.cpp's server commits ([#1724](https://github.com/mmogr/gglib/issues/1724)) ([6cded37](https://github.com/mmogr/gglib/commit/6cded37e5bed7ad9ba06e9f7e8a29215ae1d1c76)), closes [#1722](https://github.com/mmogr/gglib/issues/1722)
* **gguf:** what a file is comes from its header, never its name ([#1731](https://github.com/mmogr/gglib/issues/1731)) ([f8d3de7](https://github.com/mmogr/gglib/commit/f8d3de7ea6bf3a40ae3266d33166e88d28be760d))
* **quant:** the follow-ups the quant stack's reviews left ([#1741](https://github.com/mmogr/gglib/issues/1741)) ([cc34c9c](https://github.com/mmogr/gglib/commit/cc34c9c5a39dde4b42f6ca7bad43e3e1e615f638))


### Documentation

* **models:** name models that come with a projector ([#1716](https://github.com/mmogr/gglib/issues/1716)) ([1675a79](https://github.com/mmogr/gglib/commit/1675a79632bbdfa1c8c17f7c7b443948a55f619b))
* **readme:** the lead says what gglib is before what it does ([#1730](https://github.com/mmogr/gglib/issues/1730)) ([18f43a6](https://github.com/mmogr/gglib/commit/18f43a6c6e4251d2ff82c1ae2100a22c97d78b94))


### Internal

* **core:** a file's role is never read from its name ([#1737](https://github.com/mmogr/gglib/issues/1737)) ([cfc35c1](https://github.com/mmogr/gglib/commit/cfc35c1240b0a1e830065644c4f88a290426b692))
* **core:** the closed quantization enum is gone ([#1738](https://github.com/mmogr/gglib/issues/1738)) ([9ccb5fe](https://github.com/mmogr/gglib/commit/9ccb5fe683130bdcdd2af82dd7d809147c9b244d))
* **deps:** move llama.cpp's pin from b11669 to b11960 ([#1715](https://github.com/mmogr/gglib/issues/1715)) ([e990d9c](https://github.com/mmogr/gglib/commit/e990d9c9b2b8a8bc6c9810d598bf65863cf07954))
* **deps:** move stable-diffusion.cpp's pin from master-1000-95ff762 to master-1025-8ee08e3 ([#1714](https://github.com/mmogr/gglib/issues/1714)) ([2394bd4](https://github.com/mmogr/gglib/commit/2394bd467ca49944dc6762f2246783a5b65ffae9))
* **engine-pins:** a /approve comment on the pull request writes the approval ([#1723](https://github.com/mmogr/gglib/issues/1723)) ([f324875](https://github.com/mmogr/gglib/commit/f3248750a8b32bbae630fb3f9e413ac320bcd165))
* **proxy:** the objects gglib reads from llama-server are held to the recording ([#1726](https://github.com/mmogr/gglib/issues/1726)) ([37736f0](https://github.com/mmogr/gglib/commit/37736f03869100a4337dea1ad25702e8b27673b1))
* **release:** cut a maintenance line and backport to it by label ([#1733](https://github.com/mmogr/gglib/issues/1733)) ([4d0f168](https://github.com/mmogr/gglib/commit/4d0f1683e3402cae861d5c9e962843818f037185))
* **release:** maintenance lines release/X.Y.x carry a stable version's patches ([#1732](https://github.com/mmogr/gglib/issues/1732)) ([8b49e12](https://github.com/mmogr/gglib/commit/8b49e12d7363b6f804ee50621ed8bfc6f4f80f8e))
* the check's comment reads top down ([#1729](https://github.com/mmogr/gglib/issues/1729)) ([309864b](https://github.com/mmogr/gglib/commit/309864b2dd8db763511c33cdba7affebb8fb0bc1))

## [0.30.0-rc.2](https://github.com/mmogr/gglib/compare/v0.30.0-rc.1...v0.30.0-rc.2) (2026-11-01)


### ⚠ BREAKING CHANGES

* **cli:** `gglib --remote <command>` no longer parses; the flag goes after the command it is for.

### What gglib now does

* **cli:** --remote is offered only by the commands that reach the paired machine ([#1709](https://github.com/mmogr/gglib/issues/1709)) ([dcfba8b](https://github.com/mmogr/gglib/commit/dcfba8b56ec04ac00cb5c59a30fb82e9008e71c6))


### What it stopped getting wrong

* **cli:** gglib image --remote draws with the paired machine's image model ([#1711](https://github.com/mmogr/gglib/issues/1711)) ([728ee36](https://github.com/mmogr/gglib/commit/728ee3618df814a52f46300d569e28b523addc23)), closes [#1707](https://github.com/mmogr/gglib/issues/1707)


### Internal

* **cli:** every route the tunnel carries is reached by a command or exempted ([#1708](https://github.com/mmogr/gglib/issues/1708)) ([5727676](https://github.com/mmogr/gglib/commit/5727676e9e7c2da1058f2d61eaee90f896123af1))
* **cli:** the CLI reaches the paired machine through FarProxy ([#1710](https://github.com/mmogr/gglib/issues/1710)) ([8eaf859](https://github.com/mmogr/gglib/commit/8eaf85946658361c2469be9253343257d43bff5b))

## [0.30.0-rc.1](https://github.com/mmogr/gglib/compare/v0.29.0...v0.30.0-rc.1) (2026-11-01)


### ⚠ BREAKING CHANGES

* **mcp:** the manual lifecycle is gone ([#1704](https://github.com/mmogr/gglib/issues/1704))
* **mcp:** tools and list ask the daemon, and start and stop are gone ([#1703](https://github.com/mmogr/gglib/issues/1703))

### What it stopped getting wrong

* **benchmark:** compare counts its tokens and keeps the thinking apart ([#1702](https://github.com/mmogr/gglib/issues/1702)) ([2999e9c](https://github.com/mmogr/gglib/commit/2999e9c371cc03961e6d075315b4be1736454254)), closes [#1690](https://github.com/mmogr/gglib/issues/1690)
* **mcp:** tools and list ask the daemon, and start and stop are gone ([#1703](https://github.com/mmogr/gglib/issues/1703)) ([318a022](https://github.com/mmogr/gglib/commit/318a0223d31398de64482783d441a9484cad16c1)), closes [#1689](https://github.com/mmogr/gglib/issues/1689)
* **proxy:** two models with one name get two ids ([#1705](https://github.com/mmogr/gglib/issues/1705)) ([be96abb](https://github.com/mmogr/gglib/commit/be96abb2d0af6c51dc7af605e3edd93d70d941b8)), closes [#1648](https://github.com/mmogr/gglib/issues/1648)
* **remote:** disable lets go of the serve slot before it drains ([#1701](https://github.com/mmogr/gglib/issues/1701)) ([514f504](https://github.com/mmogr/gglib/commit/514f5041d53e4750fc432c3ddc4b30ab28a239d4)), closes [#1646](https://github.com/mmogr/gglib/issues/1646)
* **runtime:** a pid that names a process group is never signalled ([#1700](https://github.com/mmogr/gglib/issues/1700)) ([6ac773e](https://github.com/mmogr/gglib/commit/6ac773e7dc8ff46ecb8d939d8fca45fa4b265acc)), closes [#1647](https://github.com/mmogr/gglib/issues/1647)


### Internal

* **mcp:** the manual lifecycle is gone ([#1704](https://github.com/mmogr/gglib/issues/1704)) ([11208b8](https://github.com/mmogr/gglib/commit/11208b84617d793b07bb164b4b1de9b086453077)), closes [#1699](https://github.com/mmogr/gglib/issues/1699)
* **promote:** the stable release is made from the candidate's tag, not from main ([#1697](https://github.com/mmogr/gglib/issues/1697)) ([48303e8](https://github.com/mmogr/gglib/commit/48303e814905739ea04ee4e0bab4b9a24862814d))

## [0.29.0](https://github.com/mmogr/gglib/compare/v0.28.0...v0.29.0) (2026-10-31)

0.29.0-rc.7, promoted unchanged. The candidates below make up this release.

## [0.29.0-rc.7](https://github.com/mmogr/gglib/compare/v0.29.0-rc.6...v0.29.0-rc.7) (2026-10-31)


### ⚠ BREAKING CHANGES

* **cli:** -y/--yes for a flag that only answers the confirmation, and no global --models-dir ([#1693](https://github.com/mmogr/gglib/issues/1693))

### What it stopped getting wrong

* **daemon:** a stop waits until the daemon has let go of its lock ([#1691](https://github.com/mmogr/gglib/issues/1691)) ([7898b3d](https://github.com/mmogr/gglib/commit/7898b3d64323714d6adc7582e5bfa81bfdac2b61))


### Documentation

* **cli:** ROCm in backticks, as clippy's doc_markdown asks ([#1695](https://github.com/mmogr/gglib/issues/1695)) ([cef3f28](https://github.com/mmogr/gglib/commit/cef3f280063cbed083b827719e17f3d4c87582a9))
* the architecture diagrams and tables match the code ([#1692](https://github.com/mmogr/gglib/issues/1692)) ([039e7a6](https://github.com/mmogr/gglib/commit/039e7a6ebd1d3d8e154a8dcb7702bb6ea0f46583))


### Internal

* **cli:** -y/--yes for a flag that only answers the confirmation, and no global --models-dir ([#1693](https://github.com/mmogr/gglib/issues/1693)) ([8c8ec2d](https://github.com/mmogr/gglib/commit/8c8ec2d5bad68df9dd9cef78e487a4652520afb7))

## [0.29.0-rc.6](https://github.com/mmogr/gglib/compare/v0.29.0-rc.5...v0.29.0-rc.6) (2026-10-31)


### What it stopped getting wrong

* **ci:** the tag is made with the App's token on every path ([#1686](https://github.com/mmogr/gglib/issues/1686)) ([503d563](https://github.com/mmogr/gglib/commit/503d56334c4ae4f39c606467b1372777b4847bba)), closes [#1685](https://github.com/mmogr/gglib/issues/1685)
* **ci:** the tagging workflow run by hand tags with the App's token ([#1684](https://github.com/mmogr/gglib/issues/1684)) ([f2604e2](https://github.com/mmogr/gglib/commit/f2604e2bf4b00b15ea1d37d9cd5ae16ff7ce7108)), closes [#1683](https://github.com/mmogr/gglib/issues/1683)


### Internal

* **release:** the tagging workflow runs by hand, without waiting for CI ([#1682](https://github.com/mmogr/gglib/issues/1682)) ([7d44a34](https://github.com/mmogr/gglib/commit/7d44a34536ce0d98fd33e959db5cf22d2e08b848))

## [0.29.0-rc.5](https://github.com/mmogr/gglib/compare/v0.29.0-rc.4...v0.29.0-rc.5) (2026-10-31)


### What it stopped getting wrong

* **ci:** the release job can relabel the release PR ([#1681](https://github.com/mmogr/gglib/issues/1681)) ([12c4430](https://github.com/mmogr/gglib/commit/12c44308c2539621f757ebfb4d5cf7a4c9d8b6ce)), closes [#1679](https://github.com/mmogr/gglib/issues/1679)


### Documentation

* **readme:** one badge for the stable release, one for the release candidate ([#1678](https://github.com/mmogr/gglib/issues/1678)) ([240a8fd](https://github.com/mmogr/gglib/commit/240a8fdded555b64a6723658c100a8f210622d89))
* **readme:** the badges say where gglib installs from and how each workflow stands ([#1677](https://github.com/mmogr/gglib/issues/1677)) ([7328f74](https://github.com/mmogr/gglib/commit/7328f74e91af2e8791b88b07ca2e48ef7a8501ac))

## [0.29.0-rc.4](https://github.com/mmogr/gglib/compare/v0.29.0-rc.3...v0.29.0-rc.4) (2026-10-31)


### What gglib now does

* **packaging:** pacman and dnf repositories, and one install command for every distro ([#1669](https://github.com/mmogr/gglib/issues/1669)) ([253a523](https://github.com/mmogr/gglib/commit/253a52319e2071b66317b124e742c3ffb6db3a29))


### What it stopped getting wrong

* **ci:** rustdoc renders each crate after the crates it links to ([#1665](https://github.com/mmogr/gglib/issues/1665)) ([c964ee6](https://github.com/mmogr/gglib/commit/c964ee65308b42b93e3c19058acb734959c25b02)), closes [#1664](https://github.com/mmogr/gglib/issues/1664)
* **download:** a cancel is answered once the .part holds what arrived ([#1662](https://github.com/mmogr/gglib/issues/1662)) ([1932f30](https://github.com/mmogr/gglib/commit/1932f30a796dc4072ec9dc55e0284152033998d6)), closes [#1661](https://github.com/mmogr/gglib/issues/1661)
* **download:** the requirements test bounds the packages rather than pinning them ([#1671](https://github.com/mmogr/gglib/issues/1671)) ([d78338e](https://github.com/mmogr/gglib/commit/d78338e4273479775a5ec885a34c836cef4264ac)), closes [#1670](https://github.com/mmogr/gglib/issues/1670)


### Internal

* **cost:** the macOS and Windows jobs run only when a change can reach them ([#1663](https://github.com/mmogr/gglib/issues/1663)) ([cbea86a](https://github.com/mmogr/gglib/commit/cbea86a7ec87c14e96294e1c59f780824eaad06d))
* **deps:** update hf-xet requirement in /crates/gglib-download/scripts ([#1666](https://github.com/mmogr/gglib/issues/1666)) ([d88e717](https://github.com/mmogr/gglib/commit/d88e717f6dd43c071f31474a33962e62a02ca77a))
* **deps:** update huggingface-hub requirement ([#1668](https://github.com/mmogr/gglib/issues/1668)) ([67c9adb](https://github.com/mmogr/gglib/commit/67c9adb13772f14ab081fdcc89942448cb840c93))
* **hygiene:** actionlint in the gate, pinned actions, and least access per job ([#1672](https://github.com/mmogr/gglib/issues/1672)) ([c0ebf03](https://github.com/mmogr/gglib/commit/c0ebf0399fcaf9c6231814330c2eaf0257e04617))
* **release:** the release builds outlive the CI run that tags ([#1667](https://github.com/mmogr/gglib/issues/1667)) ([b8d3937](https://github.com/mmogr/gglib/commit/b8d3937693a7b659519f695ceb356e904c11414e))

## [0.29.0-rc.3](https://github.com/mmogr/gglib/compare/v0.29.0-rc.2...v0.29.0-rc.3) (2026-10-31)


### Internal

* **badges:** one crate list drives the badges, coverage and boundaries, and the badges branch is pruned ([#1652](https://github.com/mmogr/gglib/issues/1652)) ([e380b3c](https://github.com/mmogr/gglib/commit/e380b3cce6ab12ff60fd85261024117361d4a996))
* **labels:** a fix closes a triaged issue ([#1655](https://github.com/mmogr/gglib/issues/1655)) ([1820ec3](https://github.com/mmogr/gglib/commit/1820ec385cfec1b28a0b3806d6aaa81271197741))
* **release:** release-please keeps the release PR, and Promote ships the stable ([#1654](https://github.com/mmogr/gglib/issues/1654)) ([d12ed14](https://github.com/mmogr/gglib/commit/d12ed143a15b199f855716271bef3b6193123300))
