import * as fs from "node:fs";
import * as os from "node:os";
import * as path from "node:path";

const supportedArches = ["arm64", "x64"];

/**
 * Get the binary name from the current OS platform and architecture.
 * Supports Linux (arm64, x64) and macOS (Apple Silicon).
 */
export function getBinaryName(platform = os.platform(), arch = os.arch()) {
  if (platform === "darwin") {
    if (arch !== "arm64") {
      throw new Error(`This action does not support macOS arch='${arch}'; use an Apple Silicon runner`);
    }
    return "decay-darwin-arm64";
  }

  if (platform === "linux") {
    if (!supportedArches.includes(arch)) {
      throw new Error(
        `This action does not support Linux arch='${arch}'`,
      );
    }
    return `decay-${arch}`;
  }

  throw new Error(`This action does not support platform='${platform}'`);
}

/**
 * Read state value from the Github injected values
 * @param {string} key
 * @returns
 */
export function getState(key) {
  const githubKey = `STATE_${key}`;
  return process.env[githubKey];
}

/**
 * Append state to the Github state file
 * which can be read on subsequent Github Action commands
 * @param {string} key
 * @param {string} value
 */
export function saveState(key, value) {
  // A newline in the value would inject a second state entry.
  if (typeof value !== "string" || /[\r\n]/.test(value)) {
    throw new Error(`State value for ${key} must be a single-line string`);
  }
  const state = `${key}=${value}\n`;
  const stateFilePath = process.env.GITHUB_STATE;
  if (typeof stateFilePath !== "string") {
    throw new Error("GITHUB_STATE file not available");
  }
  fs.appendFileSync(stateFilePath, state);
}

/**
 * Parse a saved process ID.
 * Returns null unless the value is a positive integer written in digits.
 * A zero or negative pid would signal a process group.
 * @param {string | undefined} value
 * @returns {number | null}
 */
export function parsePid(value) {
  if (typeof value !== "string" || !/^[0-9]+$/.test(value)) {
    return null;
  }
  const pid = Number(value);
  return Number.isSafeInteger(pid) && pid > 0 ? pid : null;
}

/**
 * Check whether the given process ID is still running
 * @param {number} pid
 */
export function isProcessRunning(pid) {
  try {
    // If sig is 0, then no signal is sent, but existence and permission
    // checks are still performed; this can be used to check for the
    // existence of a process ID or process group ID that the caller is
    // permitted to signal.
    // See: https://man7.org/linux/man-pages/man2/kill.2.html
    return process.kill(pid, 0);
  } catch (error) {
    return error.code === "EPERM";
  }
}

/**
 * Sleep for the given time in milliseconds.
 * Resolves early when the signal aborts.
 * @param {number} timeInMills
 * @param {AbortSignal} [signal]
 */
export function sleep(timeInMills, signal) {
  return new Promise((resolve) => {
    if (signal?.aborted) {
      resolve();
      return;
    }
    const onAbort = () => {
      clearTimeout(timer);
      resolve();
    };
    const timer = setTimeout(() => {
      signal?.removeEventListener("abort", onAbort);
      resolve();
    }, timeInMills);
    signal?.addEventListener("abort", onAbort, { once: true });
  });
}

/**
 * Build the health check URL for a server host and port.
 * Wildcard and empty hosts map to loopback. IPv6 hosts get brackets.
 * @param {string | undefined} host
 * @param {string | number} port
 * @returns {string}
 */
export function healthUrl(host, port) {
  let target = (host ?? "").replace(/^\[|\]$/g, "");
  if (target === "" || target === "0.0.0.0") {
    target = "127.0.0.1";
  } else if (target === "::") {
    target = "::1";
  }
  if (target.includes(":")) {
    target = `[${target}]`;
  }
  return `http://${target}:${port}/management/health`;
}

/**
 * Check if the server is healthy by polling the health endpoint.
 * Returns false at once when the signal aborts.
 * @param {string} url - The health check URL
 * @param {{ retries?: number, signal?: AbortSignal }} [options]
 * @returns {Promise<boolean>} true if health check passes, false otherwise
 */
export async function checkHealth(url, { retries = 20, signal } = {}) {
  let attempt = 0;
  let backoff = 100; // Start with 100ms

  while (attempt < retries) {
    if (signal?.aborted) {
      return false;
    }
    try {
      const timeout = AbortSignal.timeout(2000); // 2s timeout per request
      const response = await fetch(url, {
        method: "GET",
        signal: signal ? AbortSignal.any([signal, timeout]) : timeout,
      });

      if (response.ok) {
        return true;
      }
    } catch (error) {
      // Connection refused, timeout, abort - try again unless aborted
    }

    await sleep(backoff, signal);
    backoff = Math.min(backoff * 2, 2000); // Cap at 2s
    attempt++;
  }

  return false;
}

export const MAX_LOG_BYTES = 1024 * 1024;

/**
 * Read the last bytes of a log file.
 * Returns null when the file does not exist.
 * @param {string} file
 * @param {number} [maxBytes]
 * @returns {{ text: string, truncated: boolean } | null}
 */
export function readLogTail(file, maxBytes = MAX_LOG_BYTES) {
  let fd;
  try {
    fd = fs.openSync(file, "r");
  } catch (error) {
    if (error.code === "ENOENT") {
      return null;
    }
    throw error;
  }
  try {
    const { size } = fs.fstatSync(fd);
    const length = Math.min(size, maxBytes);
    const buffer = Buffer.alloc(length);
    fs.readSync(fd, buffer, 0, length, size - length);
    return { text: buffer.toString("utf-8"), truncated: size > maxBytes };
  } finally {
    fs.closeSync(fd);
  }
}

export function colorString(color, msg) {
  return `${color}${msg}${consoleColor.Reset}`;
}

export const consoleColor = {
  Reset: "\x1b[0m",
  FgBlack: "\x1b[30m",
  FgRed: "\x1b[31m",
  FgGreen: "\x1b[32m",
  FgYellow: "\x1b[33m",
  FgBlue: "\x1b[34m",
  FgMagenta: "\x1b[35m",
  FgCyan: "\x1b[36m",
  FgWhite: "\x1b[37m",
  FgGray: "\x1b[90m",
};

export const LOGS_DIR = path.resolve(os.tmpdir(), "decay_logs");
export const DECAY_PID_KEY = "DECAY_SERVER_PID";
