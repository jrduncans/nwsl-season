#!/bin/sh
# Cargo runs this in place of rustc, for the WebAssembly build only.
#
# Cargo gives every crate a hash that ends up in its symbol names, and the order
# of functions in the file follows those names. For a crate with a build script
# or a macro, the hash depends on the machine that builds it. Use the crate's name
# and version instead, so that every machine builds the same file.
set -eu

rustc=$1
shift

case " $* " in
*" wasm32-unknown-unknown "*) ;;
*) exec "$rustc" "$@" ;;
esac

for arg in "$@"; do
	shift
	case $arg in
	metadata=*) arg="metadata=$CARGO_PKG_NAME-$CARGO_PKG_VERSION" ;;
	esac
	set -- "$@" "$arg"
done
exec "$rustc" "$@"
