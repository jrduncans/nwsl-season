# Telemetry registry

The names that `nwsl-publisher` sends to Honeycomb, as an OpenTelemetry
semantic-convention registry. The [telemetry guide](../docs/telemetry/README.md) says how
to change it.

- `registry/manifest.yaml` pins the OpenTelemetry semantic conventions it builds on.
- `registry/publisher.yaml` has the publisher's spans and attributes, and
  `registry/common.yaml` what they share.
- `policies/` has this project's own rules: each `nwsl.*` text attribute needs an example,
  and has to say whether its values are few or many.
- `templates/registry/markdown` generates the
  [catalog](../docs/telemetry/catalog/README.md).
