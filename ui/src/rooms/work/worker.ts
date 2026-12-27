import { createRuntime, type Command } from "./jobs";

const handle = createRuntime(async () => {
    const response = await fetch("/room-miner.wasm", {cache: "no-cache"});
    if (!response.ok) throw new Error("room-miner.wasm: " + response.status);
    return WebAssembly.compile(await response.arrayBuffer());
}, reply => (self as unknown as Worker).postMessage(reply));

self.onmessage = ({data}: MessageEvent<Command>) => handle(data);
