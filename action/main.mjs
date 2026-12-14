import { spawn } from "node:child_process";
import { resolve } from "node:path";
import {
  LOGS_DIR,
  DECAY_PID_KEY,
  saveState,
  getBinaryName,
  checkHealth,
  isProcessRunning,
  healthUrl,
  sleep,
  colorString,
  consoleColor,
} from "./util.mjs";

const __dirname = new URL(".", import.meta.url).pathname;

const binaryName = getBinaryName();
console.log(`Starting server with binary '${binaryName}'`);

const serverBinary = resolve(__dirname, `./${binaryName}`);

// Capture stdout/stderr for debugging startup failures
const decayProcess = spawn(serverBinary, [], {
  detached: true,
  stdio: ["ignore", "pipe", "pipe"],
  env: {
    ...process.env,
    LOGS_DIRECTORY: LOGS_DIR,
  },
});

const pid = decayProcess.pid;

// Save the pid at spawn so the post step can stop the server after any later failure.
if (pid !== undefined) {
  try {
    saveState(DECAY_PID_KEY, String(pid));
  } catch (err) {
    try {
      process.kill(pid, "SIGKILL");
    } catch {
      // The child may already be gone.
    }
    console.error(`Failed to save the server pid: ${err.message}`);
    process.exit(1);
  }
}

// Collect startup output for error reporting
let startupOutput = "";
decayProcess.stdout?.on("data", (data) => {
  startupOutput += data.toString();
});
decayProcess.stderr?.on("data", (data) => {
  startupOutput += data.toString();
});

let processExited = false;
let exitCode = null;
let exitSignal = null;
const exitController = new AbortController();

decayProcess.on("exit", (code, signal) => {
  processExited = true;
  exitCode = code;
  exitSignal = signal;
  exitController.abort();
});

const closed = new Promise((resolve) => decayProcess.once("close", resolve));

decayProcess.on("error", (err) => {
  console.error(`Failed to start decay server: ${err.message}`);
  process.exit(1);
});

// Get host and port from env (same as Rust app does)
const host = process.env.HOST || "127.0.0.1";
const port = process.env.PORT || "8000";

console.log(`Waiting for server to become healthy at ${host}:${port}...`);

// Wait for health check to pass
const isHealthy = await checkHealth(healthUrl(host, port), {
  retries: 20,
  signal: exitController.signal,
});

if (!isHealthy || processExited) {
  if (processExited) {
    console.error("\nTurbo Cache Server exited during startup.");
    // Let the pipes drain so the server output is complete.
    await Promise.race([closed, sleep(1000)]);
    console.error(
      exitSignal
        ? `Process was stopped by signal: ${exitSignal}`
        : `Process exited with code: ${exitCode}`,
    );
  } else {
    console.error("\nFailed to start Turbo Cache Server within 30 seconds.");
  }

  if (!processExited && isProcessRunning(pid)) {
    console.error(
      `Process is running but health check failed. Possible port conflict?`,
    );
  }

  if (startupOutput) {
    console.error("\nServer output:");
    console.error(startupOutput);
  }

  // Kill process if still running
  if (!processExited && isProcessRunning(pid)) {
    try {
      process.kill(pid, "SIGKILL");
    } catch (err) {
      // Ignore kill errors
    }
  }

  process.exit(1);
}

// Server is healthy, unref
decayProcess.unref();

console.log(`
${colorString(consoleColor.FgGreen, "Turbo Cache Server running with pid:")} "${pid}"
${colorString(consoleColor.FgGreen, "Health check passed at: ")}"${host}:${port}"

${colorString(consoleColor.FgGreen, "Server startup output:")}
${startupOutput}

${colorString(consoleColor.FgGreen, "Web server logs are being written at: ")}"${LOGS_DIR}"
`);

process.exit(0);
