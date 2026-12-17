// Package engine runs the season calculations in engine/, which are written in
// Rust and compiled to WebAssembly.
//
// Every call gets an instance of its own, with its own memory, that is dropped
// afterwards. So a panic, a full memory or a bad request in one call is an
// error from that call and nothing else. The engine can't reach the network,
// files or a clock. It stops by itself after a fixed number of steps, rather
// than on a deadline: making WebAssembly interruptible slows it about nine
// times.
package engine

import (
	"context"
	_ "embed"
	"encoding/json"
	"errors"
	"fmt"
	"sync"

	"github.com/tetratelabs/wazero"
	"github.com/tetratelabs/wazero/api"
)

// binary is built from engine/ by `mise run engine-build`. CI rebuilds it and
// fails if the bytes differ.
//
//go:embed engine.wasm
var binary []byte

// memoryPages caps an instance at 256 MiB, in pages of 64 KiB. The recorded
// seasons need a few.
const memoryPages = 256 * 16

type program struct {
	runtime  wazero.Runtime
	compiled wazero.CompiledModule
}

// compiled translates the engine to machine code, which takes about 40 ms, the
// first time something needs it.
var compiled = sync.OnceValues(func() (program, error) {
	ctx := context.Background()
	runtime := wazero.NewRuntimeWithConfig(ctx, wazero.NewRuntimeConfig().WithMemoryLimitPages(memoryPages))
	module, err := runtime.CompileModule(ctx, binary)
	if err != nil {
		return program{}, errors.Join(fmt.Errorf("compile the engine: %w", err), runtime.Close(ctx))
	}
	return program{runtime: runtime, compiled: module}, nil
})

// call runs one exported function on a JSON request. It checks ctx only before
// starting.
func call[T any](ctx context.Context, function string, request any) (T, error) {
	var response struct {
		OK    *T     `json:"ok"`
		Error string `json:"error"`
	}
	var none T
	if err := ctx.Err(); err != nil {
		return none, err
	}
	encoded, err := json.Marshal(request)
	if err != nil {
		return none, fmt.Errorf("encode the engine request: %w", err)
	}
	answer, err := run(ctx, function, encoded)
	if err != nil {
		return none, fmt.Errorf("engine %s: %w", function, err)
	}
	if err := json.Unmarshal(answer, &response); err != nil {
		return none, fmt.Errorf("engine %s: decode the response: %w", function, err)
	}
	if response.OK == nil {
		return none, fmt.Errorf("engine %s: %s", function, response.Error)
	}
	return *response.OK, nil
}

func run(ctx context.Context, function string, request []byte) (answer []byte, err error) {
	program, err := compiled()
	if err != nil {
		return nil, err
	}
	instance, err := program.runtime.InstantiateModule(ctx, program.compiled, anonymous())
	if err != nil {
		return nil, fmt.Errorf("start an instance: %w", err)
	}
	defer func() { err = errors.Join(err, instance.Close(ctx)) }()
	address, err := invoke(ctx, instance, "alloc", uint64(len(request)))
	if err != nil {
		return nil, err
	}
	if !instance.Memory().Write(api.DecodeU32(address), request) {
		return nil, errors.New("the request does not fit in memory")
	}
	packed, err := invoke(ctx, instance, function, address, uint64(len(request)))
	if err != nil {
		return nil, err
	}
	return read(instance, packed)
}

// anonymous lets instances of one module run side by side.
func anonymous() wazero.ModuleConfig { return wazero.NewModuleConfig().WithName("") }

// invoke calls a function that returns one number. When the engine panics, the
// call fails with only a trap, so the error adds what the panic said.
func invoke(ctx context.Context, instance api.Module, function string, arguments ...uint64) (uint64, error) {
	results, err := instance.ExportedFunction(function).Call(ctx, arguments...)
	if err == nil {
		return results[0], nil
	}
	if packed, messageErr := instance.ExportedFunction("panic_message").Call(ctx); messageErr == nil {
		if message, readErr := read(instance, packed[0]); readErr == nil && len(message) > 0 {
			return 0, fmt.Errorf("%s: %w", message, err)
		}
	}
	return 0, err
}

// read copies out bytes whose address is the high half of packed and whose
// length is the low half. The instance's memory is gone once it closes.
func read(instance api.Module, packed uint64) ([]byte, error) {
	view, ok := instance.Memory().Read(api.DecodeU32(packed>>32), api.DecodeU32(packed))
	if !ok {
		return nil, errors.New("the response is outside memory")
	}
	return append([]byte(nil), view...), nil
}
