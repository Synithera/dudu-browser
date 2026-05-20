#!/usr/bin/env node

import { spawn } from "node:child_process";

const isWindows = process.platform === "win32";
const args = ["dev"];

// Turbopack is the fast path on macOS/Linux. On Windows it has been more
// fragile in this repo's CSS pipeline, so fall back to the standard dev
// server there.
if (!isWindows) {
  args.push("--turbopack");
}

args.push("-p", "12341");
args.push(...process.argv.slice(2));

const child = spawn("next", args, {
  stdio: "inherit",
  shell: isWindows,
});

child.on("error", (err) => {
  console.error(`Failed to spawn next: ${err.message}`);
  process.exit(1);
});

child.on("exit", (code, signal) => {
  if (signal) {
    process.kill(process.pid, signal);
  } else {
    process.exit(code ?? 1);
  }
});
