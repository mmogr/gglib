# gglib up

From nothing to a working endpoint, in one command. `up` reads your
hardware, installs llama.cpp and the image runtime if they are missing (or
offers the pinned release when what is installed is older), recommends a model that fits your memory and downloads it (asking first),
starts the proxy, sends one real request through it to prove the endpoint
answers, prints the settings to paste into your client, and ends with what
to run next.

<p align="center">
  <img src="../assets/cli-up.gif" alt="gglib up: from nothing to a working endpoint, then a log piped into gglib q" width="800">
</p>

```bash
gglib up                      # ask before downloading
gglib up --yes                # take the recommendation
gglib up --model qwen3.6 --port 8081
```

## Running it again

Safe to re-run: an engine at its pinned release or newer and a model already
in the library are skipped, so a second run is "start the proxy" and the proof that
it answers.

<!-- snippet: up-again -->
```console
$ gglib up

  gglib up — from nothing to a working endpoint

[1/5] Hardware
    backend   Metal
    memory    96.0 GiB  (unified, usable share)
    models    /Users/mmogr/.local/share/llama_models

[2/5] Engines
    chat      llama.cpp already installed
    images    stable-diffusion.cpp already installed

[3/5] Model
    model     Qwen3.8-27B  (already installed; --model picks another)

[4/5] Endpoint
  The endpoint is already on at port 8080, serving every model, as asked.

  ✓ answered in 0.2s by Qwen3.8-27B
  Fits this machine with 128K context, of 256K trained.

  Connect your client  Model ID Qwen3.8-27B · gglib id 3

    opencode                 opencode.json, in the project or in ~/.config/opencode/
      provider.gglib.npm             @ai-sdk/openai-compatible
      provider.gglib.options.baseURL http://127.0.0.1:8080/v1
      provider.gglib.options.apiKey  gglib
      provider.gglib.models          { "Qwen3.8-27B": {} }
      model                          gglib/Qwen3.8-27B

    Cline / Roo / Continue   provider: OpenAI Compatible
      Base URL                       http://127.0.0.1:8080/v1
      API Key                        gglib  (unused, but most clients demand one)
      Model ID                       Qwen3.8-27B

    Open WebUI               Settings -> Connections -> OpenAI API
      URL                            http://127.0.0.1:8080/v1
      Key                            gglib

    VS Code Copilot (BYOK)   needs one fixed model, so serve only this one
      Run                            gglib serve 3

    Any OpenAI client        environment variables: the official SDKs read OPENAI_BASE_URL, aider and litellm OPENAI_API_BASE
      OPENAI_BASE_URL                http://127.0.0.1:8080/v1
      OPENAI_API_BASE                http://127.0.0.1:8080/v1
      OPENAI_API_KEY                 gglib
      model                          Qwen3.8-27B

    Check it from another shell:
      curl http://127.0.0.1:8080/v1/models

  Dashboard  http://127.0.0.1:8080/v1/gglib/proxy/status

  Ready. The endpoint keeps running in the background.

    gglib chat 3                        chat in this terminal
    gglib web                           open the chat page in your browser
    gglib proxy dashboard --port 8080   watch requests as they arrive
    gglib proxy stop                    stop the endpoint
```
<!-- /snippet -->

## What to know

- The endpoint keeps running on the daemon after `up` returns, until
  `gglib proxy stop`.
- The model `up` serves becomes the default when there is none, so
  `gglib q "…"` needs no `-m` afterwards. A default you set is kept.
- `up` is deliberately unconfigurable beyond `--yes`, `--model` and
  `--port`: it starts the endpoint as the stored settings describe it, as
  gglib's own start does, so with `proxy-host` stored as `0.0.0.0` it
  listens on every address and demands a key, which it generates when none
  is stored. It never changes an endpoint that is already on: serving one
  model or on another port, it is left as it is and said so, with the
  command that would change it ([Switching](proxy.md#switching)). Reach for
  [`gglib proxy`](proxy.md) to choose the host, the upstream port, sampling
  or cache behaviour.
- The image runtime is optional: skipping or failing its install never
  stops `up`. Chat models need only llama.cpp.
- `up` composes the commands it stands in for, and runs the same code:
  `config llama install`, `model download`, `proxy`. The
  [up module](../../crates/gglib-cli/src/handlers/up/README.md) lists each
  step and what it delegates to.

## Flags

`gglib up --help` lists them all.
