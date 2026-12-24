# evechain-native

Optional PyO3 acceleration module for the Evechain Python SDK.

The main evechain-sdk package is self-contained and remains fully usable without this extension. Installing evechain-sdk[native] adds this module where a wheel matching the user's Python version and platform is available.

## Install through the Python SDK extra

~~~sh
python -m pip install "evechain-sdk[native]"
~~~

The native module exposes accelerated low-level routines used by the Python SDK. It is an optional performance layer, not a second client API and not a replacement for the Python package.

The node remains authoritative for protocol validation, authorization, consensus and finality. Never treat local native execution as a way to bypass network rules.

- [Python SDK guide](https://github.com/Evechain/core/blob/main/docs/sdk/PYTHON.md)
- [Source](https://github.com/Evechain/core/tree/main/bindings/python)

License: MIT OR Apache-2.0, as declared in package metadata.
