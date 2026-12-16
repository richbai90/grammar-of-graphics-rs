# Installation

`gog` ships as a Rust crate (`gog-rs`) with a compiled Python extension (`gog._native`) built via Maturin.

## Python

### Prerequisites

- Python 3.9 or newer (Python 3.11 or newer if you load TOML theme files via `tomllib`)
- A Rust toolchain (`rustup` / `cargo`)
- `uv` (recommended) or `maturin` inside a virtual environment

### Build and install locally

With `uv`:

```sh
uv sync
uv run maturin develop
```

With a standard virtual environment:

```sh
python -m venv .venv
source .venv/bin/activate
pip install maturin
maturin develop
```

For faster rendering on large datasets, build the extension in release mode:

```sh
uv run maturin develop --release
```

{% hint style="info" %}
Whenever you modify Rust files under `src/`, re-run `maturin develop` so Python picks up the updated `gog._native` binary.
{% endhint %}

### Verify the Python install

```sh
uv run python -c "import gog; print(gog.__version__)"
```

You can also run the Python test suite or generate the example gallery:

```sh
uv run python -m unittest tests.test_python_api
uv run python -m gog.gallery gallery_py/
```

### Editor and LSP support

The public Python API (`Plot`, `Figure`, `aes`, `after_stat`, `ggplot`, `figure`, `theme`, `gog.colors`) is written in documented Python wrapping `gog._native`, with full PEP 561 type stubs in `python/gog/_native.pyi` and a `py.typed` marker.

- VS Code / Pylance uses `.vscode/settings.json` in this repository, which pins the interpreter to `.venv/bin/python` and adds `python/` to the analysis path.
- Neovim with `pyright` or `basedpyright` reads `[tool.pyright]` in `pyproject.toml`, which points to `.venv` and `python/` so hover documentation resolves without executing `.pth` files.
- Neovim with `python-lsp` (`pylsp` / `jedi`) needs Jedi pointed at the project virtual environment in your `lspconfig` setup:

  ```lua
  require('lspconfig').pylsp.setup({
    settings = {
      pylsp = {
        plugins = {
          jedi = { environment = vim.fn.getcwd() .. '/.venv/bin/python' },
        },
      },
    },
  })
  ```

## Rust

Add `gog-rs` to your `Cargo.toml` (for local checkouts, use a path dependency):

```toml
[dependencies]
gog-rs = { path = "../grammar-of-graphics-rs" }
```

### Cargo feature flags

| Feature | Purpose |
|---|---|
| *(default)* | Pure Rust plotting engine only; no Python dependency |
| `python` | Builds the PyO3 extension module (`cdylib`), used by `maturin` |
| `python-test` | Links PyO3 without `extension-module` so `cargo test --features python-test` runs cleanly |

### Verify the Rust build

```sh
cargo test
cargo run --release --example gallery gallery/
```
